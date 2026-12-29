//! A thread in the list (`sidebar-row.tsx`): a card with its lines as the settings lay them out, a line in a project's
//! folder, an outline under a thread group, or an unsent draft. It draws; `actions.rs` does.

use std::time::Duration;

use ade_core::sidebar::Status;
use ade_core::store::Section;
use gpui_kit::component::input as kit;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, BoxShadow, ClickEvent, Context, Div, ElementId, Empty, Entity, Focusable as _, Hsla, KeyDownEvent, MouseButton, Pixels, Point, Render, Role, SharedString, Stateful, Subscription,
    Toggled, Window, base, div, px,
};

use super::layout::{self, Layout};
use super::marks::{Tones, agent_mark, ago, project_mark, sign, status_glyph, status_label};
use super::menu::Place;
use super::model::{self, Dragged, RowItem, Shelf, Sweep, Thread};
use super::{Carried, Sidebar, snooze};
use crate::i18n::{tr, tr_with};
use crate::look::{fade, look, page, radius, text};
use crate::ui::icons::icon;
use crate::ui::kit::{context_menu, focus_ring, focus_visible, tabular, tooltip};
use crate::ui::{bots, nav};

/// The key under which the card of the line `key` keeps where it stands: the line has room around it.
fn card_place(key: &str) -> String {
    format!("card:{key}")
}

/// The title being written in a row.
pub struct Renaming {
    pub id: String,
    original: String,
    field: Entity<InputState>,
    _events: Subscription,
}

/// What every row of a frame is drawn with.
pub struct Drawing {
    pub tones: Tones,
    pub layout: Layout,
    /// The lines are the user's own.
    pub custom: bool,
    pub current: Option<String>,
    pub swept: Vec<String>,
    pub pressed: Vec<String>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Variant {
    Card,
    Folder,
    Outline,
}

/// An inset line of 1 px around a row.
pub fn edge(color: Hsla) -> Vec<BoxShadow> {
    vec![BoxShadow { color, offset: Default::default(), blur_radius: px(0.), spread_radius: px(1.), inset: true }]
}

/// How a row steps back: a busy one, which also dims, or a read one with nothing new.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Recedes {
    Working,
    Quiet,
}

fn recedes(status: Status, unread: bool, woke: bool, chosen: bool) -> Option<Recedes> {
    match status {
        _ if chosen => None,
        Status::Working | Status::Starting => Some(Recedes::Working),
        Status::Waiting => Some(Recedes::Quiet),
        Status::Idle | Status::Asleep => (!unread && !woke).then_some(Recedes::Quiet),
        // Done is unread; Needs you and Failed ask for the user.
        Status::Done | Status::NeedsYou | Status::Failed => None,
    }
}

/// A row under the pointer while it is dragged.
struct Ghost {
    title: String,
    width: Pixels,
    /// Where in its row the pointer took a session, which a bot may take.
    session: Option<Point<Pixels>>,
}

impl Render for Ghost {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some(chip) = self.session.and_then(|grabbed| bots::carried(&self.title, grabbed, cx)) {
            return chip;
        }
        let look = look(cx);
        let row = div().w(self.width).rounded(radius::MD).bg(look.surface_raised).border_1().border_color(look.border).px(px(10.)).py(px(6.)).opacity(0.8);
        text(row, 500, 14., 20.).text_color(look.foreground).child(div().truncate().child(self.title.clone())).into_any_element()
    }
}

/// Starts a drag of `what`, named `title`, in the list.
pub fn drags(element: Stateful<Div>, what: Dragged, title: String, cx: &mut Context<Sidebar>) -> Stateful<Div> {
    let this = cx.weak_entity();
    let began = move |what: &Dragged, window: &mut Window, cx: &mut App| {
        let _ = this.update(cx, |sidebar, cx| {
            sidebar.dragging = Some(what.clone());
            sidebar.list.hovered = None;
            sidebar.changed(window, cx);
        });
        this.read_with(cx, |sidebar, _| sidebar.list.width()).unwrap_or_default()
    };
    match what {
        // Other areas let a thread land too: they know it as `Carried`.
        Dragged::Thread(id) => element.on_drag(Carried { id: id.clone(), title }, move |carried, grabbed, window, cx| {
            let width = began(&Dragged::Thread(id.clone()), window, cx);
            let title = carried.title.clone();
            cx.new(|_| Ghost { title, width, session: Some(grabbed) })
        }),
        what => element.on_drag(what, move |what, _, window, cx| {
            let width = began(what, window, cx);
            let title = title.clone();
            cx.new(|_| Ghost { title, width, session: None })
        }),
    }
}

impl Sidebar {
    pub fn start_rename(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(original) = self.facts.any(id).filter(|thread| !thread.draft && !thread.row.archived).map(|thread| thread.row.title.clone()) else { return };
        let field = cx.new(|cx| InputState::new(window, cx).default_value(original.clone()));
        field.update(cx, |field, cx| {
            field.focus(window, cx);
            field.select_all(window, cx);
        });
        let events = cx.subscribe_in(&field, window, |sidebar, _, event: &InputEvent, window, cx| match event {
            InputEvent::PressEnter { .. } => sidebar.finish_rename(true, true, window, cx),
            InputEvent::Blur => sidebar.finish_rename(true, false, window, cx),
            _ => {}
        });
        self.renaming = Some(Renaming { id: id.into(), original, field, _events: events });
        cx.notify();
    }

    /// Enter or leaving the field saves, Escape keeps the old title; a key gives the row the keyboard back.
    fn finish_rename(&mut self, keep: bool, focus: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(renaming) = self.renaming.take() else { return };
        let title = renaming.field.read(cx).value().trim().to_string();
        if focus {
            let row = self.list.focus(&format!("row:{}", renaming.id), cx);
            window.defer(cx, move |window, cx| row.focus(window, cx));
        }
        let title = Some(title).filter(|title| keep && !title.is_empty() && *title != renaming.original);
        self.rename(&renaming.id, title, window, cx);
    }

    /// A plain click opens; Command-click picks a row, Shift-click the rows from the last picked.
    fn clicked(&mut self, id: &str, event: &ClickEvent, window: &mut Window, cx: &mut Context<Self>) {
        let modifiers = event.modifiers();
        self.chose(id, modifiers.secondary(cx), modifiers.shift, window, cx);
    }

    fn chose(&mut self, id: &str, one: bool, range: bool, window: &mut Window, cx: &mut Context<Self>) {
        if !one && !range {
            self.picked.clear();
            return self.open(id, window, cx);
        }
        self.picked = model::pick(&self.picked, self.current(cx).as_deref(), &self.facts.order, id, range);
        self.changed(window, cx);
    }

    fn pressed_key(&mut self, id: &str, key: &str, renames: bool, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let modifiers = event.keystroke.modifiers;
        // A key in the row's field or on one of its buttons is theirs.
        if !self.list.focus(key, cx).is_focused(window) {
            return;
        }
        match event.keystroke.key.as_str() {
            "enter" if modifiers.secondary(cx) && !modifiers.shift => nav::go(nav::Go::Lane { session: id.into(), replace: None }, window, cx),
            "enter" | "space" if modifiers.secondary(cx) || modifiers.shift => self.chose(id, modifiers.secondary(cx), modifiers.shift, window, cx),
            "f2" if renames && !modifiers.modified() => self.start_rename(id, window, cx),
            _ if context_menu::asked_by(event) => self.open_row_menu(id, Place::Under(self.list.bounds(&card_place(key))), window, cx),
            _ => return,
        }
        cx.stop_propagation();
    }

    /// The bot a session belongs to, with its figure.
    fn bot_of(&self, id: &str, cx: &App) -> Option<(SharedString, u32)> {
        let view = self.bots.as_ref()?.held.data(cx)?;
        let owner = &view.sessions.iter().find(|session| session.id == id)?.bot;
        view.bots.iter().find(|bot| bot.id == *owner).map(|bot| (bot.name.clone().into(), bot.avatar))
    }

    /// The words of the button under a parent, None for one without children.
    fn child_words(&self, thread: &Thread, cx: &App) -> Option<SharedString> {
        let (id, count) = (thread.row.id.as_str(), thread.row.children.to_string());
        let on = |ids: &[String]| ids.iter().any(|each| each == id);
        Some(match (thread.row.coordinator, thread.row.children) {
            (_, 0) => return None,
            (true, _) if on(&self.view.crew_shown) => tr("Show only the crew that needs you", cx),
            (true, _) => tr_with("Show the crew ({count})", &[("count", &count)], cx),
            _ if on(&self.view.folded) => tr_with("Show {count} more", &[("count", &count)], cx),
            _ => tr("Fold", cx),
        })
    }

    /// Shows or folds what is listed under `id`; `open` None turns it round.
    pub fn toggle_children(&mut self, id: &str, open: Option<bool>, window: &mut Window, cx: &mut Context<Self>) {
        let crew = self.facts.thread(id).is_some_and(|thread| thread.row.coordinator);
        let listed = if crew { &self.view.crew_shown } else { &self.view.folded };
        let expanded = listed.iter().any(|each| each == id) == crew;
        if open == Some(expanded) {
            return;
        }
        let next = super::actions::toggled(listed, id);
        self.show(|view| *(if crew { &mut view.crew_shown } else { &mut view.folded }) = next, window, cx);
    }

    /// A button of a row. With `sweep` a press on it can go over more rows.
    fn control(
        &self,
        id: &str,
        name: &'static str,
        label: SharedString,
        glyph: AnyElement,
        tone: Option<Hsla>,
        sweep: Option<Sweep>,
        act: fn(&mut Sidebar, &str, &mut Window, &mut Context<Sidebar>),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let focus = window.use_keyed_state(SharedString::from(format!("{name}:{id}")), cx, |_, cx| cx.focus_handle()).read(cx).clone();
        let ring = focus_visible(&focus, window).then(|| focus_ring(radius::MD, 0., -2., cx));
        let look = look(cx);
        let foreground = look.foreground;
        let (of, held) = (id.to_string(), id.to_string());
        let button = base::Button::new(name)
            .track_focus(&focus)
            .accessibility_label(label.clone())
            .relative()
            .flex()
            .items_center()
            .justify_center()
            .h(px(20.))
            .px(px(6.))
            .rounded(radius::MD)
            .text_color(tone.unwrap_or(look.text_muted))
            .hover(move |button| button.text_color(foreground))
            .on_click(cx.listener(move |sidebar, _, window, cx| {
                cx.stop_propagation();
                act(sidebar, &of, window, cx);
            }))
            .child(glyph)
            .children(ring);
        // The press is the button's: it neither opens the row nor drags it.
        let wrap = div().id((name, 1usize)).flex().flex_none().on_mouse_down(
            MouseButton::Left,
            cx.listener(move |sidebar, _, window, cx| {
                cx.stop_propagation();
                if let Some(sweep) = sweep {
                    sidebar.start_sweep(&held, sweep, window, cx);
                }
            }),
        );
        wrap.child(tooltip::tip(button, label))
    }

    fn controls(&self, item: &RowItem, unsent: bool, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let id = item.thread.id();
        let woke = item.thread.kept().is_some_and(|kept| kept.woke);
        match item.shelf {
            Shelf::Snoozed => {
                let act = |sidebar: &mut Sidebar, id: &str, window: &mut Window, cx: &mut Context<Sidebar>| sidebar.wake(vec![id.into()], window, cx);
                vec![self.control(id, "wake", tr("Wake thread now", cx), icon("sun", 14.).into_any_element(), None, Some(Sweep::Wake), act, window, cx).into_any_element()]
            }
            Shelf::Settled => {
                let act = |sidebar: &mut Sidebar, id: &str, window: &mut Window, cx: &mut Context<Sidebar>| sidebar.unsettle(vec![id.into()], window, cx);
                vec![self.control(id, "unsettle", tr("Un-settle thread", cx), icon("undo-2", 14.).into_any_element(), None, Some(Sweep::Unsettle), act, window, cx).into_any_element()]
            }
            _ => {
                let mut controls = Vec::new();
                if unsent {
                    let discard = self.control(id, "discard", tr("Discard draft", cx), icon("close", 14.).into_any_element(), None, None, Sidebar::discard, window, cx);
                    controls.push(discard.into_any_element());
                }
                let (label, glyph) = if woke { ("Woke from snooze", "bell") } else { ("Snooze thread", "clock") };
                let info = look(cx).info;
                let act = |sidebar: &mut Sidebar, id: &str, window: &mut Window, cx: &mut Context<Sidebar>| {
                    let at = sidebar.list.bounds(&format!("snooze:{id}"));
                    sidebar.open_snooze_menu(id, at, window, cx);
                };
                let (this, place) = (cx.weak_entity(), format!("snooze:{id}"));
                let snooze = self.control(id, "snooze", tr(label, cx), icon(glyph, 12.).into_any_element(), woke.then_some(info), None, act, window, cx);
                let snooze = base::ElementExt::on_prepaint(snooze, move |bounds, _, cx| {
                    let _ = this.update(cx, |sidebar, _| sidebar.list.place(&place, bounds));
                });
                controls.push(snooze.into_any_element());
                let act = |sidebar: &mut Sidebar, id: &str, window: &mut Window, cx: &mut Context<Sidebar>| sidebar.settle(vec![id.into()], window, cx);
                let settle = self.control(id, "settle", tr("Settle thread", cx), icon("check", 14.).into_any_element(), None, Some(Sweep::Settle), act, window, cx);
                controls.push(settle.mr(px(-4.)).into_any_element());
                controls
            }
        }
    }

    /// The label or time at a line's end; the row's controls take its place while the row is pointed at or has the
    /// keyboard.
    fn slot(&self, label: Option<SharedString>, controls: Vec<AnyElement>, color: Hsla) -> Div {
        let shown = !controls.is_empty();
        let label = label.map(|label| text(div(), 400, 12., 16.).font_features(tabular()).flex_none().whitespace_nowrap().text_color(color).when(shown, |label| label.h_0().invisible()).child(label));
        // Both have the slot's width, so the title keeps its room when they change places.
        div().flex().flex_col().flex_none().items_end().ml_auto().children(label).when(shown, |slot| slot.child(div().flex().items_center().children(controls)))
    }

    fn title_field(&self, renaming: &Renaming, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let look = look(cx);
        let focused = renaming.field.focus_handle(cx).is_focused(window);
        let line = if focused { look.foreground } else { look.border_strong };
        let ring = focused.then(|| focus_ring(radius::SM, 0., 1., cx));
        let inside = kit::Input::new(&renaming.field).appearance(false).bordered(false).focus_bordered(false).aria_label(tr("Thread title", cx)).p_0().h_auto().text_size(px(14.)).line_height(px(20.));
        let field = text(div().id("title").data("class", "sb-rename"), 500, 14., 20.)
            .flex()
            .items_center()
            .flex_1()
            .min_w_0()
            .h(px(20.))
            .px(px(4.))
            .rounded(radius::SM)
            .bg(look.surface)
            .text_color(look.foreground)
            .shadow(edge(line))
            .relative();
        let escape = cx.listener(|sidebar, event: &KeyDownEvent, window, cx| {
            if event.keystroke.key == "escape" {
                cx.stop_propagation();
                sidebar.finish_rename(false, true, window, cx);
            }
        });
        field.capture_key_down(escape).on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation()).on_click(|_, _, cx| cx.stop_propagation()).child(inside).children(ring).into_any_element()
    }

    /// What every row is: a button that opens its thread, with a menu, keys, a drag and the colors of its state.
    fn surface(&mut self, item: &RowItem, key: &str, name: String, drawing: &Drawing, window: &mut Window, cx: &mut Context<Self>) -> Stateful<Div> {
        let thread = &item.thread;
        let id = thread.id().to_string();
        let draft = item.shelf == Shelf::Drafts;
        let still = draft || item.shelf == Shelf::Archived || thread.row.archived;
        let focus = self.list.focus(key, cx);
        let ring = focus_visible(&focus, window).then(|| focus_ring(radius::MD, 0., -2., cx));
        let tones = &drawing.tones;
        let current = drawing.current.as_deref() == Some(id.as_str());
        let picked = self.picked.contains(&id) || drawing.swept.contains(&id);
        let target = self.target.as_deref() == Some(key);
        let unsent = draft || thread.info.as_ref().is_some_and(|info| info.view.draft);
        let tint = item
            .group
            .as_ref()
            .filter(|_| self.facts.prefs.group_tint)
            .and_then(|group| self.facts.prefs.groups.iter().find(|each| each.id == *group))
            .and_then(|group| super::marks::group_color(group.color.as_deref()?));

        let (rest, over) = match (current, picked, tint) {
            (true, ..) => (Some(tones.active), tones.active),
            (_, true, _) => (Some(tones.picked), tones.picked),
            (.., Some(tint)) => (Some(fade(tint, 0.09)), fade(tint, 0.09)),
            _ if target => (Some(tones.hover), tones.hover),
            _ if unsent => (Some(tones.draft), tones.draft_over),
            _ => (None, tones.hover),
        };
        let line = if target { Some(tones.target) } else { (current || picked).then_some(tones.edge) };

        let (open, menu, asked, pressed, hovered) = (id.clone(), id.clone(), focus.clone(), (id.clone(), key.to_string()), key.to_string());
        let row = div()
            .id(ElementId::Name(key.to_string().into()))
            .role(Role::Button)
            .aria_label(name)
            .aria_selected(current)
            .aria_toggled(if self.picked.contains(&id) { Toggled::True } else { Toggled::False })
            .data("session", &id)
            .data("section", item.shelf.name())
            .data("draggable", !still)
            .when(current, |row| row.data("aria-current", true))
            .when_some(tint, |row, _| row.data("tint", true))
            .when(drawing.swept.contains(&id), |row| row.data("sweeping", true))
            .when(target, |row| row.data("drop", true))
            .track_focus(&focus)
            .relative()
            .flex()
            .flex_col()
            .w_full()
            .min_w_0()
            .rounded(radius::MD)
            .text_color(look(cx).foreground)
            .when_some(rest, |row, color| row.bg(color))
            .hover(move |row| row.bg(over))
            .when_some(line, |row, line| row.shadow(edge(line)))
            .on_hover(cx.listener(move |sidebar, over: &bool, _, cx| {
                if *over {
                    sidebar.list.hovered = Some(hovered.clone());
                } else if sidebar.list.hovered.as_deref() == Some(&hovered) {
                    sidebar.list.hovered = None;
                }
                cx.notify();
            }))
            .on_click(cx.listener(move |sidebar, event: &ClickEvent, window, cx| {
                cx.stop_propagation();
                if event.click_count() == 2 && !still {
                    return sidebar.start_rename(&open, window, cx);
                }
                sidebar.clicked(&open, event, window, cx);
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |sidebar, event: &gpui_kit::MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    // The row has the keyboard once the menu closes, as after any press on it.
                    asked.focus(window, cx);
                    sidebar.open_row_menu(&menu, Place::At(event.position), window, cx);
                }),
            )
            .on_key_down(cx.listener(move |sidebar, event: &KeyDownEvent, window, cx| sidebar.pressed_key(&pressed.0, &pressed.1, !still, event, window, cx)))
            .children(ring);
        let (this, place) = (cx.weak_entity(), card_place(key));
        let row = base::ElementExt::on_prepaint(row, move |bounds, _, cx| {
            let _ = this.update(cx, |sidebar, _| sidebar.list.place(&place, bounds));
        });
        let renames = self.renaming.as_ref().is_some_and(|renaming| renaming.id == id);
        if still || renames { row } else { drags(row, Dragged::Thread(id), thread.row.title.clone(), cx) }
    }

    /// Whether the row shows its controls: it is under the pointer, has the keyboard, or a sweep takes it.
    fn pointed(&mut self, key: &str, id: &str, drawing: &Drawing, window: &Window, cx: &mut Context<Self>) -> bool {
        self.list.hovered.as_deref() == Some(key) || drawing.swept.iter().any(|swept| swept == id) || self.list.focus(key, cx).contains_focused(window, cx)
    }

    pub fn draft_row(&mut self, item: &RowItem, key: &str, drawing: &Drawing, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let thread = &item.thread;
        let view = thread.info.as_ref().map(|info| &info.view);
        let count = view.map_or(0, |view| view.attachments);
        let preview = view.map(|view| view.preview.trim().to_string()).filter(|preview| !preview.is_empty());
        let label = preview.or_else(|| (count > 0).then(|| format!("{count} {}", if count == 1 { "attachment" } else { "attachments" }))).unwrap_or_else(|| thread.row.title.clone());
        let name = if label == thread.row.title { format!("{label} {}", thread.row.project_label) } else { format!("{} {label} {}", thread.row.title, thread.row.project_label) };
        let controls = if self.pointed(key, thread.id(), drawing, window, cx) {
            let discard = self.control(thread.id(), "discard", tr("Discard draft", cx), icon("close", 12.).into_any_element(), None, None, Sidebar::discard, window, cx);
            vec![discard.into_any_element()]
        } else {
            Vec::new()
        };
        let own = self.facts.prefs.project_icons.get(&thread.row.project).map(String::as_str);
        let mark = project_mark(&thread.row.project_label, own, thread.row.monogram.is_none(), cx);
        let look = look(cx);
        let top = div()
            .flex()
            .items_center()
            .gap(px(6.))
            .min_w_0()
            .h(px(20.))
            .child(div().flex().flex_none().items_center().justify_center().size(px(14.)).text_color(look.warning).child(icon("pencil", 12.)))
            .child(text(div(), 400, 14., 20.).flex_1().min_w(px(48.)).truncate().data("class", "sb-title").text_color(look.text_secondary).child(label))
            .child(self.slot(None, controls, drawing.tones.label));
        let below = meta(drawing.tones.label).pl(px(20.)).child(mark).child(div().min_w_0().truncate().child(thread.row.project_label.clone()));
        let row = self.surface(item, key, name, drawing, window, cx).data("testid", "sidebar-draft-row").px(px(10.)).py(px(6.)).child(top).child(below);
        div().relative().py(page::px(2.)).child(row).into_any_element()
    }

    /// `last` is whether a thread group ends with it.
    pub fn thread_row(&mut self, item: &RowItem, last: bool, key: &str, drawing: &Drawing, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let thread = item.thread.clone();
        let (row, id) = (&thread.row, thread.id().to_string());
        let (kept, view) = (thread.kept(), thread.info.as_ref().map(|info| &info.view));
        let variant = match (&item.group, &item.folder) {
            (Some(_), _) => Variant::Outline,
            (_, Some(_)) => Variant::Folder,
            _ if self.view.by_project => Variant::Folder,
            _ => Variant::Card,
        };
        let still = item.shelf == Shelf::Archived || row.archived;
        let current = drawing.current.as_deref() == Some(id.as_str());
        let picked = self.picked.contains(&id);
        let woken = kept.is_some_and(|kept| kept.woke);
        // A turn that runs, failed or needs the user outranks the wake that let it back.
        let woke = woken && matches!(row.status, Status::Idle | Status::Asleep | Status::Done);
        let unsent = view.is_some_and(|view| view.draft) && !thread.draft;
        let pinned = item.shelf == Shelf::Pinned || row.section == Section::Pinned;
        let recede = recedes(row.status, thread.unread(), woken, current || picked);
        let pointed = self.pointed(key, &id, drawing, window, cx);
        let awake = pointed || current;
        // The keyboard lights the title of a row only where it shows its ring.
        let lit = self.list.hovered.as_deref() == Some(key) || focus_visible(&self.list.focus(key, cx), window);
        let now = self.now.timestamp().as_millisecond();
        let time = match item.shelf {
            Shelf::Snoozed => snooze::wake_label(kept.and_then(|kept| kept.snoozed_until.as_deref()), &self.now, &snooze::written(cx)),
            Shelf::Settled => kept.and_then(|kept| kept.settled_at).map_or_else(|| row.ago.clone(), |at| ago(at, now)),
            _ => row.ago.clone(),
        };
        let bot = self.bot_of(&id, cx);
        let state = Some(&row.state).filter(|state| !state.is_empty() && *state != status_label(row.status));
        let context = match (state, &bot) {
            (Some(state), _) => state.clone(),
            (None, Some((name, _))) => format!("{name} · {}", row.project_label),
            _ => row.project_label.clone(),
        };

        let look_now = look(cx);
        let (foreground, muted, warning, info) = (look_now.foreground, look_now.text_muted, look_now.warning, look_now.info);
        // A settled row's text has the label's color until it is pointed at.
        let quiet = item.shelf == Shelf::Settled && !awake;
        let label = drawing.tones.label;
        let title_color = match recede {
            _ if quiet => label,
            Some(_) if !lit => fade(foreground, 0.75),
            _ => foreground,
        };

        let glyph = if woke { sign(tr("Woke", cx)).text_color(info).child(icon("bell", 12.)).into_any_element() } else { status_glyph(row.status, cx).into_any_element() };
        let pen = unsent.then(|| {
            let name = tr("Unsent draft", cx);
            tooltip::tip(div().id("unsent").role(Role::Image).aria_label(name.clone()).flex().flex_none().items_center().text_color(warning).child(icon("pencil", 12.)), name)
        });
        let pin = pinned.then(|| self.pin_mark(&id, still, window, cx));
        let hot = drawing.pressed.contains(&id).then(|| {
            let name = tr("High resource use", cx);
            tooltip::tip(div().id("pressure").role(Role::Image).aria_label(name.clone()).flex().flex_none().text_color(warning).child(icon("triangle-alert", 14.)), name)
        });
        let controls = if pointed && !still { self.controls(item, unsent, window, cx) } else { Vec::new() };
        let hides_time = drawing.layout.is_hidden("time");
        let compact = variant == Variant::Outline || variant == Variant::Folder && !drawing.custom;
        let size = if compact { 13. } else { 14. };
        let field = self.renaming.as_ref().filter(|renaming| renaming.id == id).map(|renaming| self.title_field(renaming, window, cx));
        let title = |wraps: bool| match field {
            Some(field) => field,
            None => {
                let title = text(div(), if recede.is_some() { 400 } else { 500 }, size, 20.).data("class", "sb-title").flex_1().min_w(px(48.)).text_color(title_color);
                if wraps { title.line_clamp(2).text_ellipsis() } else { title.truncate() }.child(row.title.clone()).into_any_element()
            }
        };
        let review = kept.and_then(|kept| kept.pull_request.as_ref()).map(|review| {
            meta(label)
                .data("testid", "sidebar-pr-card")
                .pl(px(20.))
                .child(icon("github", 12.))
                .child(div().min_w_0().truncate().child(format!("{} {}", review.label, review.branch)))
                .children((!review.waiting.is_empty()).then(|| div().ml_auto().truncate().child(review.waiting.clone())))
                .into_any_element()
        });
        let host = view.and_then(|view| view.host.clone());
        let beside = |id: &'static str, glyph: &'static str, name: &str, wide: bool| {
            let place =
                div().id(id).flex().items_center().gap(px(6.)).min_w_0().overflow_hidden().child(icon(glyph, 14.).text_color(muted)).children(wide.then(|| div().truncate().child(name.to_string())));
            tooltip::tip(place, name.to_string().into()).into_any_element()
        };
        let name = [if woke { "Woke" } else { status_label(row.status) }, &row.title, &time, &context].into_iter().filter(|part| !part.is_empty()).collect::<Vec<_>>().join(" ");
        let line = || div().flex().items_center().gap(px(6.)).min_w_0();
        let project = || div().data("class", "sb-project").min_w_0().truncate().child(context.clone()).into_any_element();

        let named = match variant {
            Variant::Outline => "sidebar-row-outline",
            _ if compact => "sidebar-row-folder",
            _ => "sidebar-row-card",
        };
        let mut surface = self.surface(item, key, name, drawing, window, cx).data("testid", named);
        if let Some(recede) = recede {
            surface = surface.data("recede", if recede == Recedes::Working { "working" } else { "quiet" });
        }
        if compact {
            let two = variant == Variant::Outline || self.facts.prefs.multiline || review.is_some() || state.is_some();
            let wraps = two && variant == Variant::Folder;
            let top = line()
                .map(|top| if wraps { top.min_h(px(20.)) } else { top.h(px(20.)) })
                .child(glyph)
                .children(pen)
                .children(bot.as_ref().map(|bot| bot_mark(bot, cx)))
                .children(pin)
                .children(hot)
                .child(title(wraps))
                .child(self.slot(Some(time.into()), controls, label));
            surface = surface.data("class", if two { "sb-row-two" } else { "sb-row-one" });
            surface = if two { surface.px(px(8.)).py(px(4.)) } else { surface.h(px(28.)).px(px(8.)).justify_center() };
            surface = surface.when(variant == Variant::Folder, |row| row.pl(px(24.))).child(top);
            if two {
                let below = meta(label).pl(px(20.)).child(project()).child(div().flex_1().min_w_0()).children(host.map(|host| beside("environment", "hard-drive", &host, true)));
                surface = surface.child(below);
            }
            surface = surface.children(review);
        } else {
            surface = surface.px(px(10.)).py(px(6.)).when(variant == Variant::Folder, |row| row.pl(px(24.)));
            let (mut controls, mut title, mut review) = (Some(controls), Some(title), review);
            let mut lead = Some((glyph, pen, pin, hot));
            let own_review = (!drawing.custom).then(|| review.take()).flatten();
            let refs = |kind: &str| {
                let refs: Vec<String> = view.into_iter().flat_map(|view| &view.links).filter(|(each, _)| each == kind).map(|(_, number)| format!("#{number}")).collect();
                (!refs.is_empty()).then(|| div().flex_none().child(refs.join(", ")).into_any_element())
            };
            let terminals = self.shown.read(cx).terminals.get(&id).copied().unwrap_or(0);
            for (at, tokens) in drawing.layout.lines.iter().take(3).enumerate() {
                let mut nodes = Vec::new();
                let mut filled = false;
                for token in tokens {
                    let wide = !token.ends_with(":compact");
                    let node = match layout::item(token) {
                        "title" => title.take().map(|title| title(token == "title:wrap")),
                        "time" => Some(self.slot(Some(time.clone().into()), controls.take().unwrap_or_default(), label).into_any_element()),
                        "spacer" => {
                            nodes.push(div().flex_1().min_w_0().into_any_element());
                            continue;
                        }
                        "projectIcon" => Some(match &bot {
                            Some(bot) => bot_mark(bot, cx),
                            None => {
                                let own = self.facts.prefs.project_icons.get(&row.project).map(String::as_str);
                                project_mark(&row.project_label, own, row.monogram.is_none(), cx).into_any_element()
                            }
                        }),
                        "projectName" => Some(project()),
                        "agents" => Some(agent_mark(&row.agent, kept.and_then(|kept| kept.accent.as_deref()), cx)),
                        "environment" => host.as_ref().map(|host| beside("environment", "hard-drive", host, wide)),
                        "branch" => view.and_then(|view| view.branch.as_ref()).map(|branch| beside("branch", "git-branch", branch, wide)),
                        "terminals" => (terminals > 0).then(|| div().flex().flex_none().items_center().gap(px(4.)).child(icon("square-terminal", 12.)).child(terminals.to_string()).into_any_element()),
                        "subagents" => (row.children > 0).then(|| div().flex_none().child(tr_with("{count} subagents", &[("count", &row.children.to_string())], cx)).into_any_element()),
                        "pullRequest" => review.take().or_else(|| refs("pr")),
                        "issues" => refs("issue"),
                        _ => None,
                    };
                    filled |= node.is_some();
                    nodes.extend(node);
                }
                if at > 0 && !filled && !drawing.layout.keeps(at) {
                    continue;
                }
                let titled = tokens.iter().any(|token| layout::item(token) == "title");
                let shown = if at == 0 { line().h(px(20.)) } else { meta(label).pl(px(20.)) };
                let mut shown = shown.when(titled, |line| line.h_auto().min_h(px(20.)).text_color(foreground));
                if at == 0 {
                    let (glyph, pen, pin, hot) = lead.take().unwrap_or_else(|| (Empty.into_any_element(), None, None, None));
                    shown = shown.child(glyph).children(pen).children(pin).children(hot);
                }
                shown = shown.children(nodes);
                if at == 0 && hides_time {
                    shown = shown.children(controls.take().filter(|controls| !controls.is_empty()).map(|controls| self.slot(None, controls, label)));
                }
                surface = surface.child(shown.data("row-line", ["top", "middle", "bottom"][at]));
            }
            surface = surface.children(own_review);
        }
        let surface = match recede {
            // Its dimming alone moves, the ground of the others does.
            Some(Recedes::Working) => surface.transition_eased(Duration::from_millis(150)).transition_opacity_alone().opacity(if pointed { 1. } else { 0.7 }),
            _ => surface,
        };

        let children = self.child_words(&thread, cx).map(|words| {
            let (secondary, of) = (look(cx).text_secondary, id.clone());
            let focus = window.use_keyed_state(SharedString::from(format!("children:{id}")), cx, |_, cx| cx.focus_handle()).read(cx).clone();
            let ring = focus_visible(&focus, window).then(|| focus_ring(radius::SM, 0., -2., cx));
            let button = base::Button::new("children").track_focus(&focus).accessibility_label(words.clone()).relative().ml(px(12.)).px(px(8.)).py(px(2.)).rounded(radius::SM).text_color(secondary);
            text(button, 400, 12., 18.)
                .hover(move |button| button.text_color(foreground))
                .on_click(cx.listener(move |sidebar, _, window, cx| sidebar.toggle_children(&of, None, window, cx)))
                .child(words)
                .children(ring)
        });
        let look = look(cx);
        let (border, subtle) = (look.border, look.border_subtle);
        div()
            .relative()
            .py(page::px(2.))
            .when(item.depth == 1, |place| place.pl(px(12.)).child(div().absolute().top(page::px(2.)).bottom(page::px(2.)).left(px(6.)).w(page::px(1.)).bg(subtle)))
            .when(variant == Variant::Outline, |place| {
                let rail = div().absolute().top_0().left(px(10.));
                // The last row's rail turns into it.
                let rail = if last { rail.h(px(19.)).w(px(8.)).border_l_1().border_b_1().border_color(border).rounded_bl(px(4.)) } else { rail.bottom_0().w(px(1.)).bg(border) };
                // In a row under another the page's rule of its depth wins.
                place.when(item.depth != 1, |place| place.pl(px(20.))).child(rail)
            })
            .child(surface)
            .children(children.map(|button| div().flex().child(button)))
            .into_any_element()
    }

    /// A pinned row's pin; a press on it unpins, except in one that nothing changes.
    fn pin_mark(&self, id: &str, still: bool, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let look_now = look(cx);
        let (color, foreground) = (fade(look_now.text_muted, 0.65), look_now.foreground);
        if still {
            return div().id("pin").role(Role::Image).aria_label(tr("Pinned", cx)).flex().flex_none().items_center().text_color(color).child(icon("pin", 12.)).into_any_element();
        }
        let focus = window.use_keyed_state(SharedString::from(format!("pin:{id}")), cx, |_, cx| cx.focus_handle()).read(cx).clone();
        let ring = focus_visible(&focus, window).then(|| focus_ring(radius::SM, 0., -1., cx));
        let (label, of) = (tr("Unpin thread", cx), id.to_string());
        let button = base::Button::new("pin")
            .track_focus(&focus)
            .accessibility_label(label.clone())
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .rounded(radius::SM)
            .text_color(color)
            .hover(move |button| button.text_color(foreground))
            .on_click(cx.listener(move |sidebar, _, window, cx| {
                cx.stop_propagation();
                sidebar.unpin(vec![of.clone()], window, cx);
            }))
            .child(icon("pin", 12.))
            .children(ring);
        div().flex().flex_none().on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation()).child(tooltip::tip(button, label)).into_any_element()
    }
}

/// `.sb-meta`: a line under the title.
fn meta(color: Hsla) -> Div {
    text(div(), 400, 12., 16.).data("class", "sb-meta").flex().items_center().gap(px(6.)).min_w_0().mt(px(2.)).h(px(16.)).overflow_x_hidden().text_color(color)
}

fn bot_mark((name, avatar): &(SharedString, u32), cx: &App) -> AnyElement {
    tooltip::tip(div().id("bot").role(Role::Image).aria_label(name.clone()).flex().flex_none().child(bots::figure(*avatar, 14., cx)), name.clone()).into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_busy_row_and_a_read_one_step_back_until_they_are_chosen() {
        assert_eq!(recedes(Status::Working, false, false, false), Some(Recedes::Working));
        assert_eq!(recedes(Status::Starting, true, false, false), Some(Recedes::Working));
        assert_eq!(recedes(Status::Waiting, true, false, false), Some(Recedes::Quiet));
        assert_eq!(recedes(Status::Idle, false, false, false), Some(Recedes::Quiet));
        for (status, unread, woke, chosen) in [
            (Status::Idle, true, false, false),
            (Status::Asleep, false, true, false),
            (Status::Done, false, false, false),
            (Status::NeedsYou, false, false, false),
            (Status::Failed, false, false, false),
            (Status::Working, false, false, true),
        ] {
            assert_eq!(recedes(status, unread, woke, chosen), None, "{status:?}");
        }
    }
}
