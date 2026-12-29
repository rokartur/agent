//! The bots of the sidebar (`bots-panel.tsx`): their heading with the Inbox, the active work and the calendar, then the
//! bots without a project in their groups, as faces side by side or as rows like a list of chats, and the group
//! conversations. The bots of a project stand in its folder among its sessions; the sidebar draws them there with `row`.

use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::time::Duration;

use ade_core::bots::{Bot, BotState};
use ade_host::bots::{BotChange, View};
use gpui_kit::base::{ElementExt as _, Transition, transition};
use gpui_kit::component::input::{self as kit, InputEvent, InputState, MoveDown, MoveUp};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Bounds, Context, Div, DragMoveEvent, ElementId, Entity, FocusHandle, Focusable as _, Global, KeyDownEvent, Pixels, Point, Role, SharedString, Stateful, Subscription, Window, div,
    size, white,
};

use super::faces::{Beside, Ghost, Moved, aim, aimed, color_of, glow, inset, line_color, mark, marked, outset, target, time, tones, with_card};
use super::figure::{Figure, react};
use super::model::{
    BotStatus, ByBot, PanelInput, PanelItem, Step, active_work, age, amount, by_bot, columns_in, dropped, folder_name, group_names, inbox, last_active, line_of, members_of, panel_items, project_bots,
    room_at, rooms_of, shown_bots, status_of, step_in, talk_status, talks_of,
};
use super::motion::Move;
use super::parts::{Choice, button, go, now, open_bot, open_session};
use super::prefs::{self, BotPrefs, Layout};
use super::state::{Acts, BOTS, bots, change, shown};
use super::tilt::{Ground, Middle, Tilted, upright};
use crate::look::page::{px, text};
use crate::look::{fade, look, mix_srgb, radius, shadow};
use crate::query::{self, Held};
use crate::ui::icons::icon;
use crate::ui::kit::button::Variant;
use crate::ui::kit::context_menu;
use crate::ui::kit::menu::Items;
use crate::ui::kit::motion::{EASE, easing};
use crate::ui::kit::popover::Popover;
use crate::ui::kit::{part, tabular, tooltip};
use crate::ui::nav::{self, BotPlace, Page};
use crate::ui::sidebar::{self, Carried, Revert, Undo};

/// The bots with their sessions, jobs and rooms, for every view that shows some of them.
pub fn view(cx: &mut App) -> Held<View> {
    bots(cx)
}

/// How the sidebar asks for its bots.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Listed {
    /// Only those with something new.
    pub unread: bool,
    /// The projects the list leaves out.
    pub hidden: Vec<String>,
    /// The bot whose session is open without a row of its own: its row stands for it.
    pub open: Option<String>,
    /// The list is grouped by project, so a project's bots are in its folder and not in the panel.
    pub by_project: bool,
}

impl Listed {
    fn hidden(&self) -> HashSet<String> {
        self.hidden.iter().cloned().collect()
    }
}

/// The bots of each project, in the order of their rows (`projectBots`).
pub fn in_projects(listed: &Listed, cx: &mut App) -> Vec<(String, Vec<String>)> {
    let Some(view) = shown(cx) else { return Vec::new() };
    let of = by_bot(&view);
    let bots = shown_bots(&view, &prefs::get(cx).filter, &of, listed.unread, &listed.hidden());
    project_bots(&bots).into_iter().map(|(project, bots)| (project.to_string(), bots.into_iter().map(|bot| bot.id.clone()).collect())).collect()
}

/// Every bot and group conversation by its name, with the bot's role or who is in the conversation.
pub fn by_name(cx: &mut App) -> Vec<(BotPlace, String, String)> {
    let Some(view) = shown(cx) else { return Vec::new() };
    let bots = view.bots.iter().map(|bot| (BotPlace::Bot(bot.id.clone(), None), bot.name.clone(), bot.role.clone()));
    let rooms = rooms_of(&view).into_iter().map(|room| (BotPlace::Room(room.id.clone()), room.name.clone(), members_of(room, &view)));
    bots.chain(rooms).collect()
}

/// How many of the bots have something new.
pub fn news(listed: &Listed, cx: &mut App) -> usize {
    let Some(view) = shown(cx) else { return 0 };
    let of = by_bot(&view);
    shown_bots(&view, &prefs::get(cx).filter, &of, true, &listed.hidden()).len()
}

/// The figures of a folded project's bots (`Miniatures`).
pub fn miniatures(project: &str, listed: &Listed, window: &mut Window, cx: &mut App) -> Option<AnyElement> {
    let view = shown(cx)?;
    let of = by_bot(&view);
    let bots = shown_bots(&view, &prefs::get(cx).filter, &of, listed.unread, &listed.hidden());
    let (_, bots) = project_bots(&bots).into_iter().find(|(of, _)| *of == project)?;
    stack(SharedString::from(format!("bots-of-{project}")), &bots, &of, window, cx).map(IntoElement::into_any_element)
}

/// A bot's figure, `size` pixels high, as it is in a line of text.
pub fn figure(avatar: u32, size: f32, _: &App) -> AnyElement {
    Figure::new(avatar, size).into_any_element()
}

fn stack(id: impl Into<ElementId>, bots: &[&Bot], of: &ByBot, window: &mut Window, cx: &mut App) -> Option<Div> {
    let worst = worst(id, bots, of, window, cx);
    (!bots.is_empty()).then(|| div().flex().flex_none().items_center().gap(px(2.)).children(bots.iter().take(4).map(|bot| Figure::new(bot.avatar, 16.))).children(worst))
}

/// The most urgent of what `bots` are at.
fn worst(id: impl Into<ElementId>, bots: &[&Bot], of: &ByBot, window: &mut Window, cx: &mut App) -> Option<Stateful<Div>> {
    let statuses: Vec<BotStatus> = bots.iter().map(|bot| status_of(bot, of.get(bot.id.as_str()))).collect();
    let worst = [BotStatus::Asks, BotStatus::Failed, BotStatus::Working, BotStatus::Unread].into_iter().find(|status| statuses.contains(status))?;
    mark(part(&id.into(), "worst"), worst, Beside::Heading, false, window, cx)
}

// ---- What the sidebar does with a bot -------------------------------------------------------------------------------

/// The changes made in the sidebar and what is said of the last one; the rows in the folders share them with the panel.
struct Shared(Entity<Acts>);

impl Global for Shared {}

fn acts(cx: &mut App) -> Entity<Acts> {
    if let Some(shared) = cx.try_global::<Shared>() {
        return shared.0.clone();
    }
    let acts = cx.new(|_| Acts::default());
    cx.set_global(Shared(acts.clone()));
    acts
}

/// Makes a change and then calls `then` with the id of what it made; the panel says why when it fails.
fn run(change: BotChange, window: &mut Window, cx: &mut App, then: impl FnOnce(String, &mut Window, &mut App) + 'static) {
    let handle = window.window_handle();
    acts(cx).update(cx, |acts, cx| {
        acts.change(change, "", cx, move |made, cx| {
            let _ = handle.update(cx, |_, window, cx| then(made, window, cx));
        })
    });
}

fn save(bot: &Bot, change: impl FnOnce(&mut Bot), window: &mut Window, cx: &mut App) {
    let mut bot = bot.clone();
    change(&mut bot);
    run(BotChange::Save { bot }, window, cx, |_, _, _| ());
}

/// `Actions for {bot}`.
fn menu_of(bot: &Bot, view: &View, items: Items) -> Items {
    let locked = view.read_only;
    let item = |label: SharedString, act: Rc<dyn Fn(&Bot, &mut Window, &mut App)>| {
        let bot = bot.clone();
        sidebar::entry(label).on_select(move |window, cx| act(&bot, window, cx))
    };
    let state = |label: &'static str, state: BotState| item(label.into(), Rc::new(move |bot, window, cx| run(BotChange::State { bot: bot.id.clone(), state }, window, cx, |_, _, _| ())));
    let mut items = items
        .item(
            item(
                "New conversation".into(),
                Rc::new(|bot, window, cx| {
                    run(BotChange::Open { bot: bot.id.clone(), project: String::new() }, window, cx, |made, window, cx| {
                        query::invalidate(crate::ui::data::SESSIONS, cx);
                        open_session(&made, window, cx);
                    })
                }),
            )
            .disabled(locked || bot.state != BotState::Active),
        )
        .item(item("Open".into(), Rc::new(|bot, window, cx| open_bot(&bot.id, window, cx))))
        .separator()
        .item(item("Edit profile…".into(), Rc::new(|bot, window, cx| go(BotPlace::Edit(Some(bot.id.clone()), None), window, cx))))
        .item(item(
            "Clone without credentials".into(),
            Rc::new(|bot, window, cx| run(BotChange::Clone { bot: bot.id.clone() }, window, cx, |made, window, cx| go(BotPlace::Edit(Some(made), None), window, cx))),
        ))
        .item(item(if bot.captain { "Make a performer" } else { "Make a captain" }.into(), Rc::new(|bot, window, cx| save(bot, |bot| bot.captain = !bot.captain, window, cx))));
    if bot.project.is_empty() {
        for name in group_names(&view.bots).into_iter().filter(|name| *name != bot.group) {
            items = items.item(item(format!("Move to {name}").into(), Rc::new(move |bot, window, cx| save(bot, |bot| bot.group = name.clone(), window, cx))));
        }
        if !bot.group.is_empty() {
            items = items.item(item("Move out of its group".into(), Rc::new(|bot, window, cx| save(bot, |bot| bot.group.clear(), window, cx))));
        }
    } else {
        items = items.item(item("Take out of the project".into(), Rc::new(|bot, window, cx| save(bot, |bot| bot.project.clear(), window, cx))));
    }
    items.separator().item(if bot.state == BotState::Paused { state("Resume", BotState::Active) } else { state("Pause", BotState::Paused) }).item(if bot.state == BotState::Archived {
        state("Restore", BotState::Active)
    } else {
        state("Archive", BotState::Archived)
    })
}

/// Whether `bot` takes the session: it works, and the session is not its own.
fn takes(bot: &Bot, session: &str, view: &View) -> bool {
    !view.read_only && bot.state == BotState::Active && !view.sessions.iter().any(|one| one.id == session && one.bot == bot.id)
}

/// `It goes on under …`, for the login a session's history went to.
fn under(account: &str) -> String {
    let login = if account.is_empty() { "the default account".to_string() } else { format!("the account {account}") };
    format!("It goes on under {login}, with its history.")
}

fn on(account: &str) -> String {
    if account.is_empty() { "on the default account".into() } else { format!("on account {account}") }
}

/// Gives the session to `bot`, which catches it, and offers to take it back.
fn hand(bot: &Bot, session: String, window: &mut Window, cx: &mut App) {
    let work = change(BotChange::Attach { session: session.clone(), bot: bot.id.clone() }, cx);
    let (bot, handle) = (bot.clone(), window.window_handle());
    acts(cx).update(cx, |acts, cx| {
        acts.track("attach", "", work, cx, move |made, cx| {
            react(&bot.id, Move::Catch, cx);
            query::invalidate(crate::ui::data::SESSIONS, cx);
            let revert: Revert = Rc::new(move |window, cx| {
                let work = change(BotChange::HandBack { session: session.clone(), handoff: made.id.clone() }, cx);
                let handle = window.window_handle();
                cx.spawn(async move |cx| {
                    let back = work.await?;
                    let _ = handle.update(cx, |_, window, cx| {
                        query::invalidate(crate::ui::data::SESSIONS, cx);
                        if let Some(account) = back.account {
                            // What was done meanwhile keeps its own undo: the sidebar offers one at a time.
                            let undo = Undo { summary: format!("Undone, {}", on(&account)).into(), message: format!("Undone. {}", under(&account)).into(), line: true, revert: None };
                            sidebar::offer(undo, window, cx);
                        }
                    });
                    Ok(())
                })
            });
            let (summary, message) = match &made.account {
                Some(account) => (format!("Gave it to {}, {}", bot.name, on(account)), format!("Gave the thread to {}. {}", bot.name, under(account))),
                None => (format!("Gave it to {}", bot.name), format!("Gave the thread to {}.", bot.name)),
            };
            let undo = Undo { summary: summary.into(), message: message.into(), line: made.account.is_some(), revert: Some(revert) };
            let _ = handle.update(cx, |_, window, cx| sidebar::offer(undo, window, cx));
        })
    });
}

/// Has the bots dragged over `element` land at `place`, and hears where the pointer is.
fn lands<E: StatefulInteractiveElement + ParentElement>(element: E, place: String) -> E {
    let shown: Rc<Cell<Bounds<Pixels>>> = Rc::default();
    let (seen, over) = (shown.clone(), place.clone());
    element
        .on_prepaint(move |bounds, window, _| shown.set(bounds.intersect(&window.content_mask().bounds)))
        .on_drag_move(move |event: &DragMoveEvent<Moved>, _, cx| {
            let moves = dropped(&event.drag(cx).0, &over).is_some();
            aim(moves.then_some(over.as_str()), seen.get(), seen.get().contains(&event.event.position), cx);
        })
        .on_drop(move |moved: &Moved, window, cx| {
            if let Some(bot) = dropped(&moved.0, &place) {
                run(BotChange::Save { bot }, window, cx, |_, _, _| ());
            }
        })
}

/// Has the threads dragged over `element` land on `bot`.
fn takes_threads<E: StatefulInteractiveElement + ParentElement>(element: E, bot: &Bot, view: &Rc<View>) -> E {
    let shown: Rc<Cell<Bounds<Pixels>>> = Rc::default();
    let (seen, over, held) = (shown.clone(), bot.clone(), view.clone());
    let (bot, view) = (bot.clone(), view.clone());
    element
        .on_prepaint(move |bounds, window, _| shown.set(bounds.intersect(&window.content_mask().bounds)))
        .on_drag_move(move |event: &DragMoveEvent<Carried>, _, cx| {
            let taken = takes(&over, &event.drag(cx).id, &held);
            aim(taken.then_some(over.id.as_str()), seen.get(), seen.get().contains(&event.event.position), cx);
        })
        .on_drop(move |carried: &Carried, window, cx| {
            if takes(&bot, &carried.id, &view) {
                hand(&bot, carried.id.clone(), window, cx);
            }
        })
}

/// Lets a bot that is dragged land on `element`, a part of the sidebar's list that belongs to `project`
/// (`data-bot-place`). A thread that is dragged there is a `sidebar::Carried`.
pub fn lands_in_project(element: Stateful<Div>, project: &str, _: &App) -> Stateful<Div> {
    lands(element, format!("project:{project}"))
}

/// The project a dragged bot would land in now: its heading lights up.
pub fn landing_project(cx: &App) -> Option<String> {
    target(cx)?.strip_prefix("project:").map(str::to_string)
}

/// The session on its way under the pointer, and the bot that would take it (`Carried`); None while no bots show.
/// `grabbed` is where in its row the pointer took it.
pub fn carried(title: &str, grabbed: Point<Pixels>, cx: &mut App) -> Option<AnyElement> {
    let view = shown(cx)?;
    let to = aimed(cx).and_then(|id| view.bots.iter().find(|bot| bot.id == id));
    let look = look(cx);
    let ground = Ground { color: look.surface_raised, border: to.map_or(look.border, color_of), radius: px(10.), shadow: vec![shadow(0.28, 10., 30., 0.)] };
    let middle = Middle::default();
    let chip = text(crate::ui::popup(cx), 400, 13., 18.)
        .data("class", "bots-carried")
        .flex()
        .flex_col()
        .max_w(px(260.))
        .px(px(13.))
        .py(px(9.))
        .text_color(look.foreground)
        .child(div().truncate().font_weight(gpui_kit::FontWeight::MEDIUM).child(SharedString::from(title.to_string())))
        .children(to.map(|bot| {
            let words = SharedString::from(format!("Give to {}", bot.name));
            div().flex().items_center().gap(px(5.)).text_size(px(12.)).text_color(look.text_secondary).child(upright(Figure::new(bot.avatar, 14.), size(px(14.), px(14.)), middle.clone())).child(words)
        }));
    Some(div().flex().pl(grabbed.x + px(12.)).pt(grabbed.y + px(12.)).child(Tilted { child: chip.into_any_element(), ground, middle }).into_any_element())
}

// ---- A bot's row and face -------------------------------------------------------------------------------------------

fn place(window: &Window, cx: &mut App) -> Option<BotPlace> {
    match nav::shown(window, cx).read(cx).page.clone()? {
        Page::Bots(place) => Some(place),
        _ => None,
    }
}

/// Whether the bot's own page shows, or one of its sessions that has no row.
fn is_open(bot: &Bot, open: Option<&str>, window: &Window, cx: &mut App) -> bool {
    match place(window, cx) {
        Some(BotPlace::Bot(id, _)) => id == bot.id,
        Some(_) => false,
        None => open == Some(&bot.id),
    }
}

/// What every showing of a bot in the sidebar does: it opens the bot, has its menu, and is dragged.
fn stands_for(element: Stateful<Div>, bot: &Bot, view: &Rc<View>) -> Stateful<Div> {
    let (id, shown, of) = (bot.id.clone(), view.clone(), bot.clone());
    let element = context_menu::right_click_menu(element, sidebar::PADDING, move |items, _, _| menu_of(&of, &shown, sidebar::as_row(items)));
    element.on_click(move |_, window, cx| open_bot(&id, window, cx)).on_drag(Moved(bot.clone()), |moved, _, _, cx| {
        let bot = moved.0.clone();
        cx.new(|_| Ghost(bot))
    })
}

/// A bot among its project's sessions (`ProjectBot`).
pub fn row(bot: &str, listed: &Listed, window: &mut Window, cx: &mut App) -> AnyElement {
    let Some(view) = shown(cx) else { return gpui_kit::Empty.into_any_element() };
    let Some(bot) = view.bots.iter().find(|one| one.id == bot) else { return gpui_kit::Empty.into_any_element() };
    let id = SharedString::from(format!("bot-row-{}", bot.id));
    let focus = window.use_keyed_state(part(&id.clone().into(), "focus"), cx, |_, cx| cx.focus_handle().tab_stop(true)).read(cx).clone();
    bot_row(id, bot, &view, listed.open.as_deref(), &focus, 24., window, cx)
}

#[allow(clippy::too_many_arguments)]
fn bot_row(id: SharedString, bot: &Bot, view: &Rc<View>, open: Option<&str>, focus: &FocusHandle, start: f32, window: &mut Window, cx: &mut App) -> AnyElement {
    let of = super::model::belongings(view, &bot.id);
    let of = Some(&of);
    let status = status_of(bot, of);
    let line = line_of(bot, of, status);
    let (tones, current) = (tones(cx), is_open(bot, open, window, cx));
    let focused = crate::ui::kit::focus_visible(focus, window);
    let look = look(cx);
    let (foreground, border, secondary) = (look.foreground, look.border, look.text_secondary);
    let mut row = text(div(), 400, 13., 18.)
        .id(id.clone())
        .role(Role::Button)
        .aria_label(bot.name.clone())
        .aria_selected(current)
        .data("bot", &bot.id)
        .when(current, |row| row.aria_current().data("aria-current", true))
        .track_focus(focus)
        .flex()
        .items_center()
        .w_full()
        .h(px(44.))
        .gap(px(10.))
        .pr(px(8.))
        .pl(px(start))
        .rounded(radius::LG)
        .hover(move |row| row.bg(if current { tones.active } else { tones.hover }));
    if current {
        row = row.bg(tones.active).shadow(outset(tones.edge, 1.));
    }
    if focused {
        row = row.relative().shadow(inset(tones.ring, 2.)).child(outline(radius::LG, cx));
    }
    if target(cx) == Some(&bot.id) {
        row = row.shadow(inset(tones.blue, 1.)).data("drop", true);
    }
    let top = div()
        .flex()
        .items_center()
        .gap(px(6.))
        .child(div().min_w_0().truncate().text_color(foreground).font_weight(gpui_kit::FontWeight(if status == BotStatus::Unread { 600. } else { 500. })).child(SharedString::from(bot.name.clone())))
        .when(bot.captain, |top| top.child(div().flex_none().px(px(4.)).border_1().border_color(border).rounded(px(5.)).text_size(px(10.)).line_height(px(13.)).text_color(secondary).child("captain")))
        .child(time(age(last_active(of), now()), cx).ml_auto());
    let row = row
        .child(marked(part(&id.clone().into(), "figure"), bot, 22., status, Beside::Row, false, window, cx))
        .child(div().flex().flex_col().min_w_0().flex_1().child(top).child(text(div(), 400, 12., 16.).truncate().text_color(line_color(line.tone, cx)).child(SharedString::from(line.text))));
    let row = takes_threads(stands_for(row, bot, view), bot, view);
    with_card(SharedString::from(format!("hover-{id}")), &bot.id, view, focused, &[focus], row, window, cx).h_full().into_any_element()
}

// ---- The panel ------------------------------------------------------------------------------------------------------

/// How many rows are drawn past each edge of what is in sight.
const OVER: f32 = 6. * 44.;
/// How many group conversations show before the rest is asked for.
const ROOMS: usize = 5;

/// A text for a bot that is not sent yet.
struct Order {
    field: Entity<InputState>,
    _events: Subscription,
}

/// What a row of the panel is for the keys.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Row {
    Faces,
    Order,
    Group { collapsed: bool },
    Other,
}

impl Row {
    fn of(item: &PanelItem) -> Row {
        match item {
            PanelItem::Faces(_) => Row::Faces,
            PanelItem::Order(_) => Row::Order,
            PanelItem::Group { collapsed, .. } => Row::Group { collapsed: *collapsed },
            _ => Row::Other,
        }
    }
}

/// What the panel keeps between its frames.
struct Panel {
    acts: Entity<Acts>,
    unfolded: String,
    orders: HashMap<String, Order>,
    /// The bots whose order is on its way: its text stands still, and it is not sent twice.
    sending: HashSet<String>,
    /// The row the arrow keys are on; the only one Tab stops at.
    at: String,
    stops: HashMap<String, FocusHandle>,
    /// The rows as they were drawn last, with their stops, for the keys.
    rows: Vec<(Vec<String>, Row)>,
    /// The row the keys went to, until it was drawn.
    reveal: Option<String>,
    all_rooms: bool,
    width: f32,
    /// What of the rows is in sight, from their top.
    seen: (f32, f32),
    _changes: [Subscription; 3],
}

impl Panel {
    fn new(window: &mut Window, cx: &mut Context<Panel>) -> Panel {
        let acts = acts(cx);
        let held = bots(cx);
        let _changes = [cx.observe(&acts, |_, _, cx| cx.notify()), query::watch(&held, cx), crate::storage::observe(prefs::KEY, cx, |_, _, cx| cx.notify())];
        let seen = (0., f32::from(window.viewport_size().height));
        Panel {
            acts,
            unfolded: String::new(),
            orders: HashMap::new(),
            sending: HashSet::new(),
            at: String::new(),
            stops: HashMap::new(),
            rows: Vec::new(),
            reveal: None,
            all_rooms: false,
            width: 0.,
            seen,
            _changes,
        }
    }

    fn stop(&mut self, key: &str, cx: &mut Context<Panel>) -> FocusHandle {
        if let Some(bot) = key.strip_prefix("order:").and_then(|bot| self.orders.get(bot)) {
            return bot.field.focus_handle(cx);
        }
        self.stops.entry(key.to_string()).or_insert_with(|| cx.focus_handle()).clone()
    }

    fn step(&mut self, key: Option<String>, window: &mut Window, cx: &mut Context<Panel>) {
        let Some(key) = key else { return };
        let focus = self.stop(&key, cx);
        self.at = key.clone();
        self.reveal = Some(key);
        focus.focus(window, cx);
        cx.notify();
    }

    fn unfold(&mut self, bot: &Bot, view: &View, window: &mut Window, cx: &mut Context<Panel>) {
        self.unfolded = if self.unfolded == bot.id { String::new() } else { bot.id.clone() };
        cx.notify();
        if self.unfolded.is_empty() || self.orders.contains_key(&bot.id) {
            return;
        }
        let locked = view.read_only || bot.state != BotState::Active;
        let hint = if locked { "Takes no work now".to_string() } else { format!("Give {} a job…", bot.name) };
        let field = cx.new(|cx| InputState::new(window, cx).placeholder(hint));
        let id = bot.id.clone();
        let _events = cx.subscribe_in(&field, window, move |panel, _, event: &InputEvent, window, cx| match event {
            InputEvent::PressEnter { .. } => panel.send(&id, window, cx),
            _ => cx.notify(),
        });
        self.orders.insert(bot.id.clone(), Order { field, _events });
    }

    /// Whether the bot takes what is typed for it.
    fn ready(&self, bot: &str, view: &View, cx: &App) -> bool {
        let active = view.bots.iter().any(|one| one.id == bot && one.state == BotState::Active);
        let typed = self.orders.get(bot).is_some_and(|order| !order.field.read(cx).value().trim().is_empty());
        active && !view.read_only && typed && !self.sending.contains(bot)
    }

    fn send(&mut self, bot: &str, window: &mut Window, cx: &mut Context<Panel>) {
        let view = bots(cx).data(cx).cloned();
        if !view.is_some_and(|view| self.ready(bot, &view, cx)) {
            return;
        }
        let Some(order) = self.orders.get(bot) else { return };
        let (field, prompt, id) = (order.field.clone(), order.field.read(cx).value().to_string(), bot.to_string());
        // As on the bot's page, nothing is merged for it unless that is said there.
        let job = ade_core::bots::Job { no_merge: true, ..super::new_job(bot, &prompt) };
        self.sending.insert(id.clone());
        cx.notify();
        let work = change(BotChange::Start { job, attachments: Vec::new() }, cx);
        let acts = self.acts.clone();
        cx.spawn_in(window, async move |this, cx| {
            let answer = work.await;
            let _ = this.update_in(cx, |panel, window, cx| {
                panel.sending.remove(&id);
                match answer {
                    Ok(_) => field.update(cx, |field, cx| field.set_value("", window, cx)),
                    Err(error) => acts.update(cx, |acts, cx| {
                        acts.error = error.into();
                        cx.notify();
                    }),
                }
                cx.notify();
            });
        })
        .detach();
    }
}

fn fold(key: String, folded: bool, cx: &mut App) {
    prefs::change(
        |prefs| {
            prefs.collapsed.retain(|one| *one != key);
            if folded {
                prefs.collapsed.push(key);
            }
        },
        cx,
    );
}

/// The kit's own outline of the keyboard's focus, which the web draws around the panel's ring.
fn outline(corners: impl Into<Pixels>, cx: &App) -> Div {
    crate::ui::kit::focus_ring(corners, 0., 1., cx)
}

/// `.sb-text-button`.
fn text_button(id: impl Into<ElementId>, label: impl Into<SharedString>, window: &mut Window, cx: &mut App) -> Stateful<Div> {
    let (label, over, color) = (label.into(), tones(cx).hover, look(cx).foreground);
    let id = id.into();
    let focus = window.use_keyed_state(part(&id, "focus"), cx, |_, cx| cx.focus_handle().tab_stop(true)).read(cx).clone();
    let ring = crate::ui::kit::focus_visible(&focus, window).then(|| crate::ui::kit::focus_ring(radius::SM, 0., -2., cx));
    // The sidebar's own button: its measures grow with the text.
    crate::look::text(div(), 500, 12., 18.)
        .id(id)
        .role(Role::Button)
        .aria_label(label.clone())
        .track_focus(&focus)
        .relative()
        .flex()
        .flex_none()
        .items_center()
        .h(gpui_kit::px(24.))
        .px(gpui_kit::px(6.))
        .rounded(radius::SM)
        .text_color(color)
        .hover(move |button| button.bg(over))
        .child(label)
        .children(ring)
}

/// `.sb-message`.
fn message(role: Role, words: SharedString, cx: &App) -> Stateful<Div> {
    text(div(), 400, 12., 18.)
        .id("bots-message")
        .role(role)
        .flex()
        .flex_none()
        .items_center()
        .gap(px(4.))
        .mx(px(8.))
        .mb(px(4.))
        .px(px(8.))
        .py(px(4.))
        .text_color(look(cx).danger)
        .child(div().flex_1().min_w_0().child(words))
}

/// `.bots-tool`; `count` stands beside its sign in the color it is given with.
struct Tool {
    id: &'static str,
    name: SharedString,
    title: &'static str,
    count: Option<(u64, gpui_kit::Hsla)>,
    current: bool,
}

impl Tool {
    fn draw(self, sign: impl IntoElement, window: &mut Window, cx: &mut App) -> Stateful<Div> {
        let focus = window.use_keyed_state(part(&self.id.into(), "focus"), cx, |_, cx| cx.focus_handle().tab_stop(true)).read(cx).clone();
        let (muted, foreground, color) = (look(cx).surface_muted, look(cx).foreground, look(cx).text_secondary);
        let counted = self.count.is_some();
        // The count keeps its color under the pointer.
        let over = if let Some((_, color)) = self.count { color } else { foreground };
        let mut tool = div()
            .id(self.id)
            .role(Role::Button)
            .aria_label(self.name)
            .track_focus(&focus)
            .relative()
            .flex()
            .flex_none()
            .h(px(26.))
            .items_center()
            .justify_center()
            .rounded(radius::MD)
            .text_color(self.count.map_or(color, |(_, color)| color))
            .hover(move |tool| tool.bg(muted).text_color(over))
            .when(self.current, |tool| tool.bg(muted).text_color(over));
        tool = if counted { text(tool, 600, 11., 16.).font_features(tabular()).gap(px(4.)).px(px(6.)) } else { tool.w(px(26.)) };
        if crate::ui::kit::focus_visible(&focus, window) {
            tool = tool.shadow(inset(tones(cx).ring, 2.)).child(outline(radius::MD, cx));
        }
        let tool = tool.child(sign).children(self.count.map(|(count, _)| SharedString::from(amount(count))));
        tooltip::tip(tool, self.title.into())
    }
}

/// The panel over the sidebar's list with the rooms under it (`BotsPanel`, `BotRooms`); `seen` is the sidebar's choice
/// between all and unread, which the panel places. None, when bots are switched off, draws neither it nor the line under
/// it.
pub fn panel(listed: &Listed, seen: Option<AnyElement>, window: &mut Window, cx: &mut App) -> Option<AnyElement> {
    if !crate::prefs::get(cx).show_bots {
        return None;
    }
    let held = bots(cx);
    let panel = window.use_keyed_state("bots-panel", cx, Panel::new);
    let rule = div().flex_none().h(px(1.)).m(px(8.)).bg(look(cx).border);
    let Some(view) = held.data(cx).cloned() else {
        let failed = held.error(cx).cloned();
        let words = match &failed {
            Some(error) => format!("The bots could not be read. {error}").into(),
            None => "Reading the bots…".into(),
        };
        let line = message(if failed.is_some() { Role::Alert } else { Role::Status }, words, cx)
            .when(failed.is_some(), |line| line.child(text_button("bots-retry", "Retry", window, cx).on_click(|_, _, cx| query::invalidate(BOTS, cx))));
        return Some(div().flex().flex_col().child(line).child(rule).into_any_element());
    };
    let rooms = if listed.unread { Vec::new() } else { rooms(&panel, &view, window, cx) };
    let body = panel.update(cx, |panel, cx| panel.draw(listed, &view, seen, window, cx));
    Some(div().flex().flex_col().child(body).children(rooms).child(rule).into_any_element())
}

/// The group conversations, over the sessions.
fn rooms(panel: &Entity<Panel>, view: &View, window: &mut Window, cx: &mut App) -> Vec<AnyElement> {
    let (all, rooms) = (panel.read(cx).all_rooms, rooms_of(view));
    let here = place(window, cx);
    let tones = tones(cx);
    let mut drawn: Vec<AnyElement> = Vec::new();
    for room in rooms.iter().take(if all { usize::MAX } else { ROOMS }) {
        let id = SharedString::from(format!("bots-room-{}", room.id));
        let focus = window.use_keyed_state(part(&id.clone().into(), "focus"), cx, |_, cx| cx.focus_handle().tab_stop(true)).read(cx).clone();
        let current = matches!(&here, Some(BotPlace::Room(id)) if *id == room.id);
        let to = room.id.clone();
        let mut row = text(div(), 400, 13., 18.)
            .id(id)
            .role(Role::Button)
            .aria_label(room.name.clone())
            .aria_selected(current)
            .track_focus(&focus)
            .flex()
            .items_center()
            .w_full()
            .h(px(32.))
            .gap(px(10.))
            .px(px(8.))
            .rounded(radius::LG)
            .hover(move |row| row.bg(if current { tones.active } else { tones.hover }));
        if current {
            row = row.bg(tones.active).shadow(outset(tones.edge, 1.));
        }
        if crate::ui::kit::focus_visible(&focus, window) {
            row = row.relative().shadow(inset(tones.ring, 2.)).child(outline(radius::LG, cx));
        }
        drawn.push(
            row.on_click(move |_, window, cx| go(BotPlace::Room(to.clone()), window, cx))
                .child(icon("users", 16.))
                .child(div().min_w_0().flex_1().truncate().child(SharedString::from(room.name.clone())))
                .child(time(age(room_at(room), now()), cx).ml_auto())
                .into_any_element(),
        );
    }
    if rooms.len() > ROOMS {
        let label = if all { "Show fewer".to_string() } else { format!("Show all {} group conversations", rooms.len()) };
        let panel = panel.clone();
        let more = text_button("bots-more", label, window, cx).px(px(8.)).on_click(move |_, _, cx| {
            panel.update(cx, |panel, cx| {
                panel.all_rooms = !panel.all_rooms;
                cx.notify();
            })
        });
        drawn.push(div().flex().child(more).into_any_element());
    }
    drawn
}

impl Panel {
    fn draw(&mut self, listed: &Listed, view: &Rc<View>, seen: Option<AnyElement>, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let prefs = prefs::get(cx);
        let of = by_bot(view);
        let hidden = listed.hidden();
        let columns = if prefs.layout == Layout::Faces { columns_in(self.width) } else { 0 };
        let unfolded = self.unfolded.clone();
        let items = panel_items(&PanelInput {
            view,
            of: &of,
            filter: &prefs.filter,
            collapsed: &prefs.collapsed,
            projects: listed.by_project,
            unread: listed.unread,
            hidden: &hidden,
            columns,
            unfolded: Some(&unfolded),
        });
        self.rows = items.iter().map(|item| (item.stops(), Row::of(item))).collect();
        let stops: Vec<String> = items.iter().flat_map(PanelItem::stops).collect();
        for stop in &stops {
            if self.stop(stop, cx).is_focused(window) {
                self.at = stop.clone();
            }
        }
        if !stops.contains(&self.at) {
            self.at = stops.first().cloned().unwrap_or_default();
        }
        for stop in &stops {
            let _ = self.stop(stop, cx).tab_stop(*stop == self.at);
        }
        self.stops.retain(|key, focus| stops.contains(key) || focus.is_focused(window));

        let (mut top, mut slots) = (0., Vec::new());
        for item in &items {
            let (start, height) = (top, item.height());
            top += height;
            let near = start < self.seen.1 + OVER && top > self.seen.0 - OVER;
            // The keys' row stays drawn when the wheel moves it out of sight, or Tab would lose the list.
            if near || item.stops().contains(&self.at) {
                slots.push(self.slot(item, start, height, view, &of, listed, &prefs, window, cx));
            }
        }
        let this = cx.weak_entity();
        let inner = div().relative().flex_none().h(px(top)).children(slots).on_prepaint(move |bounds, window, cx| {
            let mask = window.content_mask().bounds;
            let seen = (f32::from(mask.top() - bounds.top()), f32::from(mask.bottom() - bounds.top()));
            let width = f32::from(bounds.size.width) + 16.;
            let moved = this.update(cx, |panel, _| {
                let far = (panel.seen.0 - seen.0).abs().max((panel.seen.1 - seen.1).abs()) > OVER / 2.;
                let wider = columns_in(panel.width) != columns_in(width) || panel.width == 0.;
                (panel.seen, panel.width) = (seen, width);
                far || wider
            });
            if moved.unwrap_or(false) {
                let this = this.clone();
                window.on_next_frame(move |_, cx| {
                    let _ = this.update(cx, |_, cx| cx.notify());
                });
            }
        });
        let heading = self.heading(view, window, cx);
        let muted = look(cx).text_secondary;
        let acts = self.acts.clone();
        let error = acts.read(cx).error.clone();
        text(div(), 400, 13., 18.)
            .id("bots")
            .role(Role::Group)
            .aria_label("Bots")
            .data("class", "bots-panel")
            .flex()
            .flex_col()
            .flex_none()
            .on_key_down(cx.listener(|panel, event: &KeyDownEvent, window, cx| panel.key(event, window, cx)))
            .child(heading)
            .children(seen.map(|seen| {
                let filter = filter(view, &prefs, window, cx);
                div().flex().flex_none().items_center().justify_between().gap(px(8.)).pt(px(2.)).pr(px(2.)).pb(px(6.)).pl(px(6.)).child(seen).child(filter)
            }))
            .when(view.read_only, |panel| {
                let button = text_button("bots-unlock", "Let them work", window, cx).on_click(|_, window, cx| run(BotChange::ReadOnly { on: false }, window, cx, |_, _, _| ()));
                panel.child(
                    text(div(), 400, 12., 16.)
                        .id("bots-lock")
                        .role(Role::Status)
                        .flex()
                        .flex_none()
                        .items_center()
                        .gap(px(8.))
                        .px(px(8.))
                        .py(px(6.))
                        .text_color(muted)
                        .child(icon("mode-supervised", 14.))
                        .child(div().flex_1().min_w_0().child("Bots are read-only"))
                        .child(button),
                )
            })
            .when(!error.is_empty(), |panel| {
                let button = text_button("bots-dismiss", "Dismiss", window, cx).on_click(move |_, _, cx| acts.update(cx, |acts, cx| acts.dismiss(cx)));
                panel.child(message(Role::Alert, error, cx).child(button))
            })
            .child(inner)
            .into_any_element()
    }

    fn heading(&mut self, view: &Rc<View>, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let (waiting, running) = (inbox(view).len() as u64, active_work(view, &Default::default(), now()).len() as u64);
        let here = match &nav::shown(window, cx).read(cx).modal {
            Some(Page::Bots(place)) => Some(place.clone()),
            _ => None,
        };
        let tones = tones(cx);
        let name = if waiting > 0 { format!("Inbox, {waiting}") } else { "Inbox".into() };
        let current = here == Some(BotPlace::Inbox) || here == Some(BotPlace::Work) && running == 0;
        let inbox = Tool { id: "bots-inbox", name: name.into(), title: "Inbox and active work", count: (waiting > 0).then_some((waiting, tones.amber)), current }
            .draw(icon("inbox", 16.), window, cx)
            .on_click(|_, window, cx| go(BotPlace::Inbox, window, cx));
        let work = (running > 0).then(|| {
            let sign = mark("bots-work-mark", BotStatus::Working, Beside::Line, true, window, cx).map_or_else(|| gpui_kit::Empty.into_any_element(), IntoElement::into_any_element);
            let tool = Tool { id: "bots-work", name: format!("Active work, {running}").into(), title: "Active work", count: Some((running, tones.green)), current: here == Some(BotPlace::Work) };
            tool.draw(sign, window, cx).on_click(|_, window, cx| go(BotPlace::Work, window, cx))
        });
        let calendar = Tool { id: "bots-calendar", name: "Calendar".into(), title: "Calendar", count: None, current: here == Some(BotPlace::Calendar) }
            .draw(icon("calendar", 16.), window, cx)
            .on_click(|_, window, cx| go(BotPlace::Calendar, window, cx));
        let under: Rc<Cell<Bounds<Pixels>>> = Rc::default();
        let measured = under.clone();
        let add = Tool { id: "bots-add", name: "Add a bot or a conversation".into(), title: "Add a bot or a conversation", count: None, current: false }
            .draw(icon("plus", 16.), window, cx)
            .on_prepaint(move |bounds, _, _| measured.set(bounds))
            .on_click(move |_, window, cx| {
                let to = |label: &'static str, place: BotPlace| sidebar::entry(label).on_select(move |window, cx| go(place.clone(), window, cx));
                context_menu::open_menu(
                    under.get().bottom_left(),
                    sidebar::PADDING,
                    move |items, _, _| {
                        sidebar::as_row(items)
                            .item(to("New bot", BotPlace::Edit(None, None)))
                            .item(to("New group conversation", BotPlace::Room(String::new())))
                            .separator()
                            .item(to("Import from Grok Bot", BotPlace::Import(String::new())))
                    },
                    window,
                    cx,
                )
            });
        let color = look(cx).text_secondary;
        let heading = div()
            .id("bots-heading")
            .flex()
            .flex_none()
            .h(px(32.))
            .items_center()
            .gap(px(2.))
            .pl(px(8.))
            .pr(px(2.))
            .rounded(px(8.))
            .when(target(cx) == Some("group:"), |heading| heading.shadow(inset(tones.blue, 1.)))
            .child(text(div(), 500, 12., 16.).flex_1().text_color(color).child("Bots"))
            .child(inbox)
            .children(work)
            .child(calendar)
            .child(add);
        lands(heading, "group:".into()).into_any_element()
    }

    #[allow(clippy::too_many_arguments)]
    fn slot(&mut self, item: &PanelItem, start: f32, height: f32, view: &Rc<View>, of: &ByBot, listed: &Listed, prefs: &BotPrefs, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let bot = match item {
            PanelItem::Bot(bot) | PanelItem::Order(bot) | PanelItem::Talk { bot, .. } | PanelItem::Talks { bot, .. } => Some(*bot),
            PanelItem::Faces(bots) => bots.first().copied(),
            PanelItem::Group { .. } | PanelItem::Note(_) => None,
        };
        let place = match (item, bot) {
            (PanelItem::Group { key, .. }, _) => key.clone(),
            (_, Some(bot)) if !bot.project.is_empty() => format!("project:{}", bot.project),
            (_, bot) => format!("group:{}", bot.map_or("", |bot| &bot.group)),
        };
        let lit = matches!(item, PanelItem::Group { .. } | PanelItem::Note(_)) && target(cx) == Some(&place);
        let blue = tones(cx).blue;
        let reveal = self.reveal.as_ref().is_some_and(|key| item.stops().contains(key));
        if reveal {
            self.reveal = None;
        }
        let drawn = self.item(item, view, of, listed, prefs, window, cx);
        let slot = div()
            .id(SharedString::from(format!("slot-{}", item.key())))
            .data("bot-place", &place)
            .absolute()
            .left_0()
            .w_full()
            .top(px(start))
            .h(px(height))
            .when(lit, |slot| slot.rounded(px(8.)).shadow(inset(blue, 1.)))
            .child(drawn)
            .when(reveal, |slot| slot.on_prepaint(|bounds, window, _| window.request_autoscroll(bounds)));
        lands(slot, place).into_any_element()
    }

    #[allow(clippy::too_many_arguments)]
    fn item(&mut self, item: &PanelItem, view: &Rc<View>, of: &ByBot, listed: &Listed, prefs: &BotPrefs, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        match item {
            PanelItem::Bot(bot) => {
                let focus = self.stop(&bot.id, cx);
                bot_row(SharedString::from(format!("bot-{}", bot.id)), bot, view, listed.open.as_deref(), &focus, 8., window, cx)
            }
            PanelItem::Faces(bots) => {
                let columns = columns_in(self.width);
                let faces: Vec<AnyElement> = bots.iter().map(|bot| self.face(bot, view, of, listed, window, cx)).collect();
                let empty = columns.saturating_sub(faces.len());
                div().flex().h_full().children(faces).children((0..empty).map(|_| div().flex_1().flex_basis(px(0.)))).into_any_element()
            }
            PanelItem::Order(bot) => self.order(bot, view, window, cx),
            PanelItem::Talk { bot, session } => {
                let to = session.id.clone();
                self.under(&item.key(), Some(bot), session.title.clone().into(), 30., window, cx)
                    .on_click(move |_, window, cx| open_session(&to, window, cx))
                    .child(div().min_w_0().flex_1().truncate().child(SharedString::from(session.title.clone())))
                    .children(mark(SharedString::from(format!("mark-{}", session.id)), talk_status(session), Beside::Line, false, window, cx))
                    .child(time(age(session.updated, now()), cx))
                    .into_any_element()
            }
            PanelItem::Talks { bot, count } => {
                let (to, words) = (bot.id.clone(), SharedString::from(format!("All {count} conversations")));
                let secondary = look(cx).text_secondary;
                // Its own height is a talk's; the slot is 2 px lower.
                let row = self.under(&item.key(), None, words.clone(), 30., window, cx);
                text(row, 400, 12., 17.).text_color(secondary).on_click(move |_, window, cx| open_bot(&to, window, cx)).child(words).into_any_element()
            }
            PanelItem::Group { key, name, project, collapsed, bots } => self.group(key, name, project, *collapsed, bots, of, window, cx),
            PanelItem::Note(words) => {
                let first = !listed.unread && !prefs.filter.on();
                let button = first.then(|| text_button("bots-first", "Make the first one", window, cx).on_click(|_, window, cx| go(BotPlace::Edit(None, None), window, cx)));
                text(div(), 400, 12., 18.).flex().items_center().p(px(8.)).text_color(look(cx).text_secondary).child(*words).children(button).into_any_element()
            }
        }
    }

    /// `.bots-talk`: a row under a face, on the line in its bot's color.
    fn under(&mut self, key: &str, bot: Option<&Bot>, name: SharedString, height: f32, window: &mut Window, cx: &mut Context<Self>) -> Stateful<Div> {
        let focus = self.stop(key, cx);
        let tones = tones(cx);
        let focused = crate::ui::kit::focus_visible(&focus, window);
        let color = bot.map_or(look(cx).border, color_of);
        let hover = tones.hover;
        let name_of: SharedString = format!("under-{key}").into();
        // The ground under the pointer starts beside the line.
        let ground = div().absolute().top_0().bottom_0().right_0().left(px(16.)).rounded(px(8.)).group_hover(name_of.clone(), move |ground| ground.bg(hover));
        text(div(), 400, 13., 18.)
            .id(SharedString::from(key.to_string()))
            .group(name_of)
            .role(Role::Button)
            .aria_label(name)
            .track_focus(&focus)
            .relative()
            .flex()
            .w_full()
            .h(px(height))
            .items_center()
            .gap(px(8.))
            .pl(px(22.))
            .pr(px(8.))
            .child(ground)
            .child(line(color))
            .when(focused, |row| row.rounded(px(8.)).shadow(inset(tones.ring, 2.)).child(outline(px(8.), cx)))
    }

    fn order(&mut self, bot: &Bot, view: &Rc<View>, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let Some(field) = self.orders.get(&bot.id).map(|order| order.field.clone()) else { return gpui_kit::Empty.into_any_element() };
        let locked = view.read_only || bot.state != BotState::Active;
        let (ready, sending) = (self.ready(&bot.id, view, cx), self.sending.contains(&bot.id));
        let focused = field.focus_handle(cx).is_focused(window);
        let (tint, id) = (color_of(bot), bot.id.clone());
        let look = look(cx);
        let (border, surface, foreground, secondary) = (look.border, look.surface, look.foreground, look.text_secondary);
        let inside = kit::Input::new(&field)
            .appearance(false)
            .bordered(false)
            .focus_bordered(false)
            .readonly(locked || sending)
            .aria_label(SharedString::from(format!("Give {} a job", bot.name)))
            .h_auto()
            .py_0()
            .pl(px(10.))
            .pr(px(34.))
            .text_size(px(13.))
            .line_height(px(18.));
        let (up, down) = (format!("order:{}", bot.id), format!("order:{}", bot.id));
        div()
            .id(SharedString::from(format!("order-{}", bot.id)))
            .role(Role::Form)
            .relative()
            .flex()
            .w_full()
            .h(px(42.))
            .items_center()
            .pl(px(22.))
            .pr(px(2.))
            // The arrow keys go on through the rows; the other keys are the text's.
            .capture_action(cx.listener(move |panel, _: &MoveUp, window, cx| {
                cx.stop_propagation();
                panel.walk(&up, Step::Up, window, cx);
            }))
            .capture_action(cx.listener(move |panel, _: &MoveDown, window, cx| {
                cx.stop_propagation();
                panel.walk(&down, Step::Down, window, cx);
            }))
            .child(line(tint))
            .child(
                div().flex().flex_1().min_w_0().h(px(30.)).items_center().rounded(px(9.)).border_1().border_color(if focused { tint } else { border }).bg(surface).text_color(foreground).child(inside),
            )
            .child(
                div()
                    .id("order-send")
                    .role(Role::Button)
                    .aria_label("Start the job")
                    .aria_disabled(!ready)
                    .absolute()
                    .right(px(7.))
                    .flex()
                    .size(px(22.))
                    .items_center()
                    .justify_center()
                    .rounded(px(7.))
                    .map(|send| if ready { send.bg(tint).text_color(white()) } else { send.text_color(secondary) })
                    .child(icon("arrow-up", 14.))
                    .when(ready, |send| send.on_click(cx.listener(move |panel, _, window, cx| panel.send(&id, window, cx)))),
            )
            .into_any_element()
    }

    #[allow(clippy::too_many_arguments)]
    fn group(&mut self, key: &str, name: &str, project: &str, collapsed: bool, bots: &[&Bot], of: &ByBot, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let focus = self.stop(key, cx);
        let (tones, secondary) = (tones(cx), look(cx).text_secondary);
        let count = if bots.len() == 1 { "1 bot".to_string() } else { format!("{} bots", bots.len()) };
        let sign = if collapsed {
            stack(SharedString::from(format!("stack-{key}")), bots, of, window, cx).map(IntoElement::into_any_element)
        } else {
            worst(SharedString::from(format!("worst-{key}")), bots, of, window, cx).map(IntoElement::into_any_element)
        };
        let to = key.to_string();
        let row = text(div(), 400, 12., 18.)
            .id(SharedString::from(key.to_string()))
            .role(Role::Button)
            .aria_label(format!("{name}, {count}"))
            .aria_expanded(!collapsed)
            .track_focus(&focus)
            .flex()
            .items_center()
            .w_full()
            .h(px(30.))
            .gap(px(6.))
            .px(px(8.))
            .rounded(radius::LG)
            .text_color(secondary)
            .hover(move |row| row.bg(tones.hover))
            .when(crate::ui::kit::focus_visible(&focus, window), |row| row.relative().shadow(inset(tones.ring, 2.)).child(outline(radius::LG, cx)))
            .on_click(move |_, _, cx| fold(to.clone(), !collapsed, cx))
            .child(div().min_w_0().truncate().child(SharedString::from(name.to_string())))
            .child(time(bots.len().to_string(), cx).mr_auto())
            .children(sign)
            .child(chevron(SharedString::from(format!("chevron-{key}")), !collapsed, 14., window, cx));
        if project.is_empty() { row.into_any_element() } else { tooltip::tip(row, project.to_string().into()).into_any_element() }
    }

    /// A bot as a face with its name. The count in its corner unfolds its conversations and a field for an order.
    fn face(&mut self, bot: &Bot, view: &Rc<View>, of: &ByBot, listed: &Listed, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let of = of.get(bot.id.as_str());
        let (status, talks) = (status_of(bot, of), talks_of(of).len());
        let (focus, unfolded) = (self.stop(&bot.id, cx), self.unfolded == bot.id);
        let reachable = self.at == bot.id;
        let (tones, tint) = (tones(cx), color_of(bot));
        let (current, aimed) = (is_open(bot, listed.open.as_deref(), window, cx), target(cx) == Some(&bot.id));
        let focused = crate::ui::kit::focus_visible(&focus, window);
        let said = line_of(bot, of, status).text;
        let name = [bot.name.as_str(), if bot.captain { "captain" } else { "" }, if status == BotStatus::Idle { "" } else { status.label() }, &said];
        let name = name.into_iter().filter(|part| !part.is_empty()).collect::<Vec<&str>>().join(", ");
        let group: SharedString = format!("face-{}", bot.id).into();

        let mut tile = div()
            .id(SharedString::from(format!("tile-{}", bot.id)))
            .role(Role::Button)
            .aria_label(name)
            .aria_selected(current)
            .data("bot", &bot.id)
            .when(current, |tile| tile.aria_current().data("aria-current", true))
            .track_focus(&focus)
            .relative()
            .flex()
            .flex_col()
            .size_full()
            .items_center()
            .gap(px(6.))
            .pt(px(11.))
            .px(px(4.))
            .rounded(px(12.))
            .transition_eased(Duration::from_millis(120));
        if current || unfolded {
            tile = tile.bg(fade(tint, 0.15)).hover(move |tile| tile.bg(fade(tint, 0.15)));
        } else {
            tile = tile.hover(move |tile| tile.bg(tones.hover));
        }
        if current {
            tile = tile.shadow(inset(fade(tint, 0.45), 1.));
        }
        if focused {
            tile = tile.shadow(inset(tones.ring, 2.)).child(outline(px(12.), cx));
        }
        if aimed {
            tile = tile.bg(fade(tint, 0.24)).shadow(inset(tint, 1.5)).data("drop", true);
        }
        let weight = if status == BotStatus::Unread { 650 } else { 500 };
        let foreground = look(cx).foreground;
        // A name that does not fit fills its line from the left, where a shorter one stands in the middle.
        let font = gpui_kit::Font { weight: gpui_kit::FontWeight(weight as f32), ..look(cx).sans.clone() };
        let run = gpui_kit::TextRun { len: bot.name.len(), font, color: foreground, background_color: None, underline: None, strikethrough: None };
        let room = (self.width - 16.) / columns_in(self.width) as f32 - 12.;
        let cut = window.text_system().shape_line(bot.name.clone().into(), px(12.), &[run], None).width > px(room);
        let tile = tile
            .children(glow(SharedString::from(format!("face-glow-{}", bot.id)), tint, status == BotStatus::Working, window, cx))
            .child(marked(SharedString::from(format!("face-figure-{}", bot.id)), bot, 38., status, Beside::Face, aimed, window, cx))
            .child(text(div(), weight, 12., 16.).max_w_full().when(cut, gpui_kit::Styled::w_full).px(px(2.)).truncate().text_color(foreground).child(SharedString::from(bot.name.clone())));
        let tile = stands_for(tile, bot, view);

        let key = SharedString::from(format!("count-{}", bot.id));
        let count_focus = window.use_keyed_state(part(&key.clone().into(), "focus"), cx, |_, cx| cx.focus_handle()).read(cx).clone().tab_stop(reachable);
        let count_focused = crate::ui::kit::focus_visible(&count_focus, window);
        let look = look(cx);
        let (ground, secondary) = (mix_srgb(look.foreground, 0.09, look.surface), look.text_secondary);
        let (held, of_view) = (bot.clone(), view.clone());
        // Without conversations it only leads to the field for an order, so it waits for the pointer or the keys.
        let waits = talks == 0 && !unfolded && !focus.is_focused(window) && !count_focus.is_focused(window);
        let words = match talks {
            0 => String::new(),
            1..=99 => talks.to_string(),
            _ => "99+".into(),
        };
        let count = text(div(), 400, 11., 18.)
            .id(key.clone())
            .role(Role::Button)
            .aria_label(format!("Conversations of {}, {talks}", bot.name))
            .data("over-bot", &bot.id)
            .aria_expanded(unfolded)
            .track_focus(&count_focus)
            .absolute()
            .top(px(3.))
            .right(px(3.))
            .flex()
            .h(px(18.))
            .min_w(px(18.))
            .items_center()
            .justify_center()
            .map(|count| if talks == 0 { count.px(px(3.)) } else { count.pl(px(5.)).pr(px(2.)) })
            .rounded(px(9.))
            .bg(ground)
            .text_color(secondary)
            .font_features(tabular())
            .hover(move |count| count.text_color(foreground))
            .when(waits, |count| count.invisible().group_hover(group.clone(), |count| count.visible()))
            .when(count_focused, |count| count.shadow(outset(tones.ring, 2.)).child(outline(px(9.), cx)))
            .on_click(cx.listener(move |panel, _, window, cx| {
                // The face under it opens the bot.
                cx.stop_propagation();
                panel.unfold(&held, &of_view, window, cx);
            }))
            .when(talks > 0, |count| count.child(words))
            .child(chevron(part(&key.into(), "chevron"), unfolded, 12., window, cx));
        let face = div().id(group.clone()).group(group).relative().h(px(80.)).child(tile).child(count);
        let face = takes_threads(face, bot, view);
        with_card(SharedString::from(format!("card-{}", bot.id)), &bot.id, view, focused, &[&focus, &count_focus], face, window, cx).flex_1().flex_basis(px(0.)).min_w_0().h_full().into_any_element()
    }

    /// The keys go from `key` to its neighbour among the rows as they were drawn last.
    fn walk(&mut self, key: &str, to: Step, window: &mut Window, cx: &mut Context<Self>) {
        let rows: Vec<&[String]> = self.rows.iter().map(|(stops, _)| stops.as_slice()).collect();
        let next = step_in(&rows, key, to);
        self.step(next, window, cx);
    }

    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let held = event.keystroke.modifiers;
        if held.platform || held.control || held.alt {
            return;
        }
        // The count of a face has the focus of no row: its keys are its own.
        let stops: Vec<(String, Row)> = self.rows.iter().flat_map(|(stops, row)| stops.iter().map(|stop| (stop.clone(), *row))).collect();
        let Some((key, row)) = stops.iter().find(|(stop, _)| self.stop(stop, cx).is_focused(window)).cloned() else { return };
        match (event.keystroke.key.as_str(), row) {
            ("down", _) => self.walk(&key, Step::Down, window, cx),
            ("up", _) => self.walk(&key, Step::Up, window, cx),
            // In the field of an order the other keys are the text's.
            (_, Row::Order) => return,
            ("home", _) => self.step(stops.first().map(|(stop, _)| stop.clone()), window, cx),
            ("end", _) => self.step(stops.last().map(|(stop, _)| stop.clone()), window, cx),
            ("left", Row::Faces) => self.walk(&key, Step::Left, window, cx),
            ("right", Row::Faces) => self.walk(&key, Step::Right, window, cx),
            ("right", Row::Group { collapsed: true }) => fold(key, false, cx),
            ("left", Row::Group { collapsed: false }) => fold(key, true, cx),
            _ => return,
        }
        cx.stop_propagation();
    }
}

/// The line in a bot's color that what unfolds under its face stands on.
fn line(color: gpui_kit::Hsla) -> Div {
    div().absolute().top_0().bottom_0().left(px(11.)).w(px(2.)).bg(fade(color, 0.6))
}

/// `.bots-chevron`, which turns down when what it stands for is open.
fn chevron(id: impl Into<ElementId>, open: bool, size: f32, window: &mut Window, cx: &mut App) -> impl IntoElement {
    let turn = Transition::new(Duration::from_millis(120)).easing(easing(EASE));
    let turn = transition(id.into(), if open { 0.25 } else { 0. }, turn, window, cx);
    div().flex_none().child(icon("chevron-right", size).rotate(gpui_kit::percentage(turn)))
}

fn filter(view: &Rc<View>, prefs: &BotPrefs, window: &mut Window, cx: &mut App) -> AnyElement {
    let (on, view) = (prefs.filter.on(), view.clone());
    let blue = tones(cx).blue;
    let _ = window;
    let sign = move |trigger: crate::ui::kit::popover::Trigger| Filter { trigger, on, blue };
    Popover::new("bots-filter")
        .trigger(sign)
        .content(move |_, _, cx| {
            let prefs = prefs::get(cx);
            let filter = prefs.filter.clone();
            let set = |change: fn(&mut super::model::PanelFilter, String)| move |value: String, _: &mut Window, cx: &mut App| prefs::change(|prefs| change(&mut prefs.filter, value), cx);
            let groups = group_names(&view.bots).into_iter().map(|name| (name.clone(), name));
            let mut projects: Vec<(String, String)> = Vec::new();
            for bot in view.bots.iter().filter(|bot| !bot.project.is_empty()) {
                if !projects.iter().any(|(path, _)| *path == bot.project) {
                    projects.push((bot.project.clone(), folder_name(&bot.project).to_string()));
                }
            }
            div()
                .flex()
                .flex_col()
                .gap(px(8.))
                .child(
                    Choice::new("filter-layout", "Show bots as", if prefs.layout == Layout::Rows { "rows" } else { "faces" })
                        .options([("faces", "Faces"), ("rows", "Rows with what they say")])
                        .on_change(|value, _, cx| prefs::change(|prefs| prefs.layout = if value == "rows" { Layout::Rows } else { Layout::Faces }, cx)),
                )
                .child(
                    Choice::new("filter-role", "Role", &filter.role)
                        .options([("", "Any role"), ("captains", "Captains"), ("performers", "Performers")])
                        .on_change(set(|filter, value| filter.role = value)),
                )
                .child(Choice::new("filter-group", "Group", &filter.group).options([("", "Any group")]).options(groups).on_change(set(|filter, value| filter.group = value)))
                .child(Choice::new("filter-project", "Project", &filter.project).options([("", "Any project")]).options(projects).on_change(set(|filter, value| filter.project = value)))
                .child(
                    Choice::new("filter-state", "State", &filter.status)
                        .options([("", "Any state")])
                        .options(BotStatus::ALL.map(|status| (status.key(), status.label())))
                        .options([("archived", "Archived")])
                        .on_change(set(|filter, value| filter.status = value)),
                )
                .child(button("filter-clear", "Clear the filter", Variant::Ghost).disabled(!filter.on()).on_click(|_, _, cx| prefs::change(|prefs| prefs.filter = Default::default(), cx)))
        })
        .w(px(240.))
        .p(px(10.))
        .into_any_element()
}

/// The sign that opens the filter, blue while one is on.
#[derive(IntoElement)]
struct Filter {
    trigger: crate::ui::kit::popover::Trigger,
    on: bool,
    blue: gpui_kit::Hsla,
}

impl RenderOnce for Filter {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = look(cx);
        let (muted, foreground) = (look.surface_muted, look.foreground);
        let color = if self.on { self.blue } else { look.text_secondary };
        let over = if self.on { self.blue } else { foreground };
        let focus = &self.trigger.focus;
        let mut sign = div()
            .id("bots-filter-sign")
            .role(Role::Button)
            .aria_label(if self.on { "Filter bots, on" } else { "Filter bots" })
            .track_focus(focus)
            .relative()
            .flex()
            .flex_none()
            .size(px(26.))
            .items_center()
            .justify_center()
            .rounded(radius::MD)
            .text_color(color)
            .hover(move |sign| sign.bg(muted).text_color(over));
        if crate::ui::kit::focus_visible(focus, window) {
            sign = sign.shadow(inset(tones(cx).ring, 2.)).child(outline(radius::MD, cx));
        }
        tooltip::tip(sign.child(icon("list-filter", 14.)), "Filter bots".into())
    }
}
