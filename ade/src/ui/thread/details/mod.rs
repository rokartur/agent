//! The card of thread details, beside the lane of the conversation or over it: what the session runs on and in, what it
//! changed, who works for it, and what is left of its limits (`thread-details.tsx`, `thread-details-blocks.tsx`,
//! `thread-details-density.ts`). Its sections are chosen and ordered by the person. Ported from T3 Code
//! (ThreadDetailsCard.tsx, ThreadDetailsBlocks.tsx and threadDetailsCardLayout.ts at 146d4b69). Copyright (c) 2026 T3
//! Tools Inc. MIT license in ade/web/public/licenses/t3-code-MIT.txt.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use ade_core::event::ConfigOption;
use ade_core::layout::Tab;
use ade_host::window::SessionInfo;
use ade_host::worktrees::ActionsView;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, AnyView, App, Bounds, Context, Div, DragMoveEvent, Entity, FocusHandle, KeyDownEvent, Pixels, Render, Role, SharedString, Subscription, Window, canvas, div, point, px};

use super::conversation::{Conversation, conversation};
use super::ground::{Wish, ground};
use crate::look::elements::{self, Hook};
use crate::look::{fade, look, radius, text};
use crate::query::{self, Held};
use crate::ui::diff::ThreadChanges;
use crate::ui::files::editors::{Mode, OpenIn};
use crate::ui::forge::{self, GitActions, ThreadLinks};
use crate::ui::icons::icon;
use crate::ui::kit::context_menu;
use crate::ui::kit::menu::{self, Items as Menu};
use crate::ui::kit::tooltip::tip;
use crate::ui::nav::{self, Go, Insert, Shown};
use crate::ui::{data, navigation, projects};
use items::{Chosen, Dragged, Item, Items, move_item};
use parts::{Lists, action, hover, wide_action};

mod info;
pub mod items;
mod lineage;
mod parts;

/// How much of the card shows when the window is short: all of it, then without the places a click away elsewhere, then
/// the essentials.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Density {
    Full,
    Compact,
    Essential,
}

impl Density {
    /// What the web's card and the end to end tests call it.
    fn key(self) -> &'static str {
        match self {
            Density::Full => "full",
            Density::Compact => "compact",
            Density::Essential => "essential",
        }
    }

    fn hides(self, item: Item) -> bool {
        use Item::*;
        match self {
            Density::Full => false,
            Density::Compact => matches!(item, Environment | Workspace | Servers | Automations | Lineage | SideChats),
            Density::Essential => Density::Compact.hides(item) || matches!(item, OpenIn | Repositories),
        }
    }
}

/// The heights the card was measured at: of the place it has, and of its content in the two fuller densities. A height
/// of 0 is not measured yet.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Heights {
    room: f32,
    full: f32,
    compact: f32,
}

impl Heights {
    /// The fullest density whose measured height fits.
    fn density(self) -> Density {
        if self.room == 0. || self.full == 0. || self.full <= self.room {
            Density::Full
        } else if self.compact == 0. || self.compact <= self.room {
            Density::Compact
        } else {
            Density::Essential
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Group {
    Machine,
    Checkout,
    Usage,
}

fn group_of(item: Item) -> Option<Group> {
    use Item::*;
    match item {
        Environment | OpenIn => Some(Group::Machine),
        Workspace | Branch | GitActions | Repositories | Changes | Scripts => Some(Group::Checkout),
        Usage | Context | MachineLoad | Pace => Some(Group::Usage),
        Servers | Automations | Lineage | SideChats | Tasks => None,
    }
}

/// Runs of neighbors that share a section.
fn runs_of(shown: &[Item]) -> Vec<Vec<Item>> {
    let mut runs: Vec<Vec<Item>> = Vec::new();
    for &item in shown {
        match runs.last_mut().filter(|run| group_of(item).is_some() && group_of(run[0]) == group_of(item)) {
            Some(run) => run.push(item),
            None => runs.push(vec![item]),
        }
    }
    runs
}

/// Whose model the agent runs, as Agent names it: before its account and context in the description of the choice, else
/// in the namespace of its id (`modelProvider`).
pub fn provider_of(config: &[ConfigOption]) -> String {
    let Some(model) = config.iter().find(|option| option.category == "model") else { return String::new() };
    let Some(choice) = model.choices.iter().find(|choice| choice.value == model.current) else { return String::new() };
    let owner = choice.description.split(" · ").next().unwrap_or_default().trim();
    if !owner.is_empty() && owner.chars().all(|char| char.is_ascii_alphanumeric() || "_.-".contains(char)) {
        return owner.into();
    }
    choice.value.split_once('/').map_or("Models", |(owner, _)| owner).into()
}

fn action_icon(name: &str) -> &'static str {
    match name {
        "debug" => "square-terminal",
        "test" => "circle-check",
        "configure" => "settings-2",
        "lint" => "search",
        "build" => "building-2",
        _ => "play",
    }
}

/// The pull requests and issues of a session. What an item needs of the agent goes into the message field.
fn links(session: String, cx: &mut Context<Details>) -> AnyView {
    let (shows, takes) = (session.clone(), session.clone());
    let open: forge::Open = Rc::new(move |kind, number, window, cx| nav::go(Go::Linked { session: shows.clone(), item: Some((kind, number)) }, window, cx));
    let hand_off: forge::HandOff = Rc::new(move |markdown, window, cx| nav::go(Go::Insert { session: takes.clone(), insert: Insert::Text(markdown) }, window, cx));
    cx.new(|cx| ThreadLinks::new(session, open, Some(hand_off), cx)).into()
}

/// A section that keeps something between two drawings: it lives while it shows.
enum Part {
    View(Option<AnyView>),
    Tasks(Entity<info::Tasks>),
    Git(Entity<GitActions>),
}

pub struct Details {
    session: String,
    conversation: Entity<Conversation>,
    info: Option<SessionInfo>,
    items: Entity<Items>,
    shown: Entity<Shown>,
    device: Held<Option<String>>,
    actions: Option<(String, Held<ActionsView>, Subscription)>,
    parts: BTreeMap<Item, Part>,
    /// The button that opens the folder in an editor, in the machine's row or in a row of its own.
    open_in: Option<(bool, Entity<OpenIn>)>,
    lists: Lists,
    /// The items the heights were measured with.
    chosen: Vec<Item>,
    heights: Heights,
    /// The sections that drew nothing when last measured.
    empty: BTreeSet<Item>,
    /// The first button, which has the keyboard once the card was opened over the conversation.
    first: FocusHandle,
    tools: FocusHandle,
    close: FocusHandle,
    grips: BTreeMap<Item, FocusHandle>,
    begun: bool,
    customizing: bool,
    /// The section in the hand, and the one it is over.
    dragged: Option<(Item, Option<Item>)>,
    _heard: Vec<Subscription>,
}

impl Details {
    pub fn new(session: String, window: &mut Window, cx: &mut Context<Details>) -> Details {
        let conversation = conversation(&session, cx);
        let items = cx.new(Items::new);
        let shown = nav::shown(window, cx);
        let sessions = data::sessions(cx);
        let device = query::query("device-name", |_| async { Ok(ade_host::environments::environment_device_name().await) }, cx).fresh_for(query::ALWAYS, cx);
        let heard = vec![
            cx.observe(&items, |_, _, cx| cx.notify()),
            cx.observe(&shown, |_, _, cx| cx.notify()),
            cx.observe(&conversation, |_, _, cx| cx.notify()),
            cx.observe(&*sessions, |this: &mut Details, _, cx| this.read(cx)),
            query::watch(&device, cx),
        ];
        let focus = |cx: &mut Context<Details>| cx.focus_handle();
        let mut this = Details {
            session,
            conversation,
            info: None,
            items,
            shown,
            device,
            actions: None,
            parts: BTreeMap::new(),
            open_in: None,
            lists: Lists::default(),
            chosen: Vec::new(),
            heights: Heights::default(),
            empty: BTreeSet::new(),
            first: focus(cx),
            tools: focus(cx),
            close: focus(cx),
            grips: Item::defaults().into_iter().map(|item| (item, cx.focus_handle())).collect(),
            begun: false,
            customizing: false,
            dragged: None,
            _heard: heard,
        };
        this.read(cx);
        this
    }

    fn read(&mut self, cx: &mut Context<Details>) {
        self.info = data::session(&self.session, cx).or_else(|| self.info.take());
        cx.notify();
    }

    fn leave(&self, window: &mut Window, cx: &mut Context<Details>) {
        nav::go(Go::Details, window, cx);
        ground(&self.session, false, window, cx).update(cx, |_, cx| cx.emit(Wish::Focus));
    }

    /// Moves a section past the next one that shows something.
    fn step(&mut self, item: Item, down: bool, window: &mut Window, cx: &mut Context<Details>) {
        let chosen = self.items.read(cx).chosen(cx);
        let blocks: Vec<Item> = self.visible(&chosen).into_iter().filter(|item| !self.empty.contains(item)).collect();
        let Some(at) = blocks.iter().position(|other| *other == item) else { return };
        let next = if down { blocks.get(at + 1) } else { at.checked_sub(1).and_then(|at| blocks.get(at)) };
        if let Some(&next) = next {
            let order = move_item(&chosen.order, item, next);
            self.items.update(cx, |items, cx| items.reorder(&order, window, cx));
        }
    }

    /// The items that are drawn. The Git actions always are, as they also answer to commands.
    fn visible(&self, chosen: &Chosen) -> Vec<Item> {
        let density = self.heights.density();
        chosen.order.iter().copied().filter(|&item| item == Item::GitActions || chosen.visible(item) && !density.hides(item)).collect()
    }

    /// Takes what the last drawing measured, and draws again when it changes what shows.
    fn measured(&mut self, density: Density, content: f32, room: f32, empty: BTreeSet<Item>, cx: &mut Context<Details>) {
        // The two pixels are the card's border; lists that grow with the work scroll instead.
        let fitting = content + 2. - self.lists.height();
        let mut heights = Heights { room: room - 20., ..self.heights };
        match density {
            Density::Full => heights.full = fitting,
            Density::Compact => heights.compact = fitting,
            Density::Essential => {}
        }
        if heights != self.heights || empty != self.empty {
            let shows = heights.density() != self.heights.density() || empty != self.empty;
            (self.heights, self.empty) = (heights, empty);
            if shows {
                cx.notify();
            }
        }
    }

    fn part(&mut self, item: Item, make: impl FnOnce(&Details, &mut Window, &mut Context<Details>) -> Option<AnyView>, window: &mut Window, cx: &mut Context<Details>) -> Option<AnyElement> {
        if !self.parts.contains_key(&item) {
            let view = make(self, window, cx);
            self.parts.insert(item, Part::View(view));
        }
        match self.parts.get(&item) {
            Some(Part::View(Some(view))) => Some(view.clone().into_any_element()),
            _ => None,
        }
    }

    /// The button that opens the folder in an editor. A session of another computer needs a folder there.
    fn open_in(&mut self, info: &SessionInfo, remote: bool, toolbar: bool, cx: &mut Context<Details>) -> Option<AnyElement> {
        if remote && info.remote_cwd.is_none() {
            return None;
        }
        if self.open_in.as_ref().is_none_or(|(as_, _)| *as_ != toolbar) {
            let (session, mode) = (self.session.clone(), if toolbar { Mode::Toolbar } else { Mode::Panel });
            self.open_in = Some((
                toolbar,
                cx.new(|cx| {
                    let mut open_in = OpenIn::new(session, remote, mode, cx);
                    open_in.bare = toolbar;
                    open_in
                }),
            ));
        }
        self.open_in.as_ref().map(|(_, view)| view.clone().into_any_element())
    }

    /// "Customize" and "Close": they come with the pointer or the focus, so that the card reads calmly at rest.
    fn tool_buttons(&self, window: &Window, cx: &mut Context<Details>) -> AnyElement {
        let me = cx.weak_entity();
        let customize = items::customize(&self.items, false, cx).on_change(move |open, _, cx| {
            let _ = me.update(cx, |this, cx| {
                this.customizing = open;
                cx.notify();
            });
        });
        let close =
            action("close", "Close thread details", hover(cx)).flex_none().track_focus(&self.close).child(icon("close", 16.)).on_click(cx.listener(|this, _, window, cx| this.leave(window, cx)));
        let shows = self.customizing || self.tools.contains_focused(window, cx);
        div().track_focus(&self.tools).flex().flex_none().opacity(if shows { 1. } else { 0. }).group_hover("details", |tools| tools.opacity(1.)).child(customize).child(close).into_any_element()
    }

    /// What `item` draws, None for nothing.
    fn draw(&mut self, item: Item, info: &SessionInfo, chosen: &Chosen, visible: &[Item], window: &mut Window, cx: &mut Context<Details>) -> Option<AnyElement> {
        let at = info.command.iter().position(|word| word == "--on");
        let remote = at.is_some();
        let muted = look(cx).text_muted;
        let overview = |_: &gpui_kit::ClickEvent, window: &mut Window, cx: &mut App| nav::go(Go::Tab(Tab::Overview), window, cx);
        let (id, lists) = (self.session.clone(), self.lists.clone());
        match item {
            Item::Environment => {
                let name = match at {
                    Some(at) => info.command.get(at + 1).cloned().unwrap_or_default(),
                    None => self.device.data(cx).and_then(|name| name.as_ref().clone()).filter(|name| !name.is_empty()).unwrap_or_else(|| "This device".into()),
                };
                let place = action("machine", name.clone(), hover(cx))
                    .track_focus(&self.first)
                    .w_full()
                    .min_w_0()
                    .child(icon(if remote { "server" } else { "laptop" }, 16.).text_color(muted))
                    .child(div().min_w_0().truncate().child(name))
                    .on_click(overview);
                let place = tip(div().id("folder").flex_1().min_w_0().child(place), info.cwd.clone().into());
                let editor = visible.contains(&Item::OpenIn).then(|| self.open_in(info, remote, true, cx)).flatten();
                Some(div().flex().items_center().h(px(32.)).child(place).child(self.tool_buttons(window, cx)).children(editor).into_any_element())
            }
            // The machine's row has the button while it shows.
            Item::OpenIn if visible.contains(&Item::Environment) => None,
            Item::OpenIn => self.open_in(info, remote, false, cx),
            Item::Workspace => (!remote && (!info.pristine || info.cwd != info.project && info.branch.is_none())).then(|| projects::actions::details_row(info, window, cx)).flatten(),
            Item::Scripts if remote => None,
            Item::Scripts => Some(self.scripts(info, cx)),
            Item::Branch => {
                if info.branch.is_none() && remote {
                    return None;
                }
                let branch = info.branch.clone().map(|branch| {
                    let requests = info.pull_requests.iter().flatten().map(ToString::to_string).collect::<Vec<_>>().join(", ");
                    let words: SharedString = if remote && !requests.is_empty() { format!("{branch} · {requests}").into() } else { branch.into() };
                    wide_action("branch", words.clone(), cx).child(icon("git-branch", 16.).text_color(muted)).child(div().min_w_0().truncate().child(words)).on_click(overview)
                });
                let links = (!remote).then(|| self.part(item, move |_, _, cx| Some(links(id, cx)), window, cx)).flatten();
                Some(div().flex().flex_col().children(branch).children(links).into_any_element())
            }
            Item::GitActions => {
                if remote || navigation::is_scratch(&info.project) {
                    return None;
                }
                // It stays alive hidden: it also opens the forms of a commit and a pull request that a command asks for.
                let Part::Git(actions) = self.parts.entry(item).or_insert_with(|| Part::Git(cx.new(|cx| GitActions::new(id, window, cx)))) else { return None };
                actions.update(cx, |actions, cx| actions.set_visible(chosen.visible(item), cx));
                Some(actions.clone().into_any_element())
            }
            Item::Repositories => (!remote).then(|| projects::actions::repositories_row(info, window, cx)).flatten(),
            Item::Changes if remote || navigation::is_scratch(&info.project) => None,
            Item::Changes => self.part(item, move |_, _, cx| Some(cx.new(|cx| ThreadChanges::new(id, |window, cx| nav::go(Go::Tab(Tab::Diff), window, cx), cx)).into()), window, cx),
            Item::Servers if remote || navigation::is_scratch(&info.project) => None,
            Item::Servers => self.part(item, move |_, _, cx| Some(cx.new(|cx| info::Servers::new(&id, lists, cx)).into()), window, cx),
            Item::Automations if remote || info.private.is_some() => None,
            Item::Automations => {
                let project = info.project.clone();
                self.part(item, move |_, _, cx| Some(cx.new(|cx| info::Automations::new(&id, &project, lists, cx)).into()), window, cx)
            }
            Item::Lineage | Item::SideChats if info.private.is_some() => None,
            Item::Lineage => self.part(item, move |this, _, cx| Some(cx.new(|cx| lineage::Lineage::new(this.conversation.clone(), lists, cx)).into()), window, cx),
            Item::SideChats => self.part(item, move |_, _, cx| Some(cx.new(|cx| lineage::SideChats::new(&id, lists, cx)).into()), window, cx),
            Item::Tasks => {
                let compact = self.heights.density() != Density::Full;
                let conversation = self.conversation.clone();
                let Part::Tasks(tasks) = self.parts.entry(item).or_insert_with(|| Part::Tasks(cx.new(|cx| info::Tasks::new(conversation, lists, cx)))) else { return None };
                tasks.update(cx, |tasks, _| tasks.compact = compact);
                Some(tasks.clone().into_any_element())
            }
            Item::Usage => self.part(item, move |this, _, cx| Some(cx.new(|cx| info::Limits::new(this.conversation.clone(), cx)).into()), window, cx),
            Item::Context => info::context(&self.conversation, window, cx),
            Item::Pace => info::pace(&self.conversation, cx),
            Item::MachineLoad => (!remote).then(|| self.part(item, move |_, _, cx| Some(cx.new(info::Load::new).into()), window, cx)).flatten(),
        }
    }

    /// The actions of the project that someone starts, and the button that adds one.
    fn scripts(&mut self, info: &SessionInfo, cx: &mut Context<Details>) -> AnyElement {
        if self.actions.as_ref().is_none_or(|(project, ..)| *project != info.project) {
            let held = data::actions(&info.project, cx);
            let watched = query::watch(&held, cx);
            self.actions = Some((info.project.clone(), held, watched));
        }
        let actions = self.actions.as_ref().and_then(|(_, held, _)| held.data(cx).cloned());
        let inline = self.shown.read(cx).inset > 0.;
        let muted = look(cx).text_muted;
        let rows: Vec<_> = actions
            .iter()
            .flat_map(|view| &view.actions)
            .filter(|action| !action.run_on_settle && !action.run_on_worktree_create)
            .map(|script| {
                let (session, id) = (self.session.clone(), script.id.clone());
                let button = wide_action(SharedString::from(format!("action {}", script.id)), format!("Run project action {}", script.name), cx);
                button.child(icon(action_icon(&script.icon), 16.)).child(div().min_w_0().truncate().child(script.name.clone())).on_click(move |_, window, cx| {
                    if !inline {
                        nav::go(Go::Details, window, cx);
                    }
                    projects::run(session.clone(), id.clone(), window, cx);
                })
            })
            .collect();
        let session = self.session.clone();
        let add = wide_action("add-action", "Add action", cx).child(icon("plus", 16.).text_color(muted)).child("Add action").on_click(move |_, window, cx| {
            if !inline {
                nav::go(Go::Details, window, cx);
            }
            projects::add_script(session.clone(), window, cx);
        });
        div().flex().flex_col().children(rows).child(add).into_any_element()
    }

    /// A section with the grip in its left gutter, by which it is moved.
    fn block(&self, item: Item, single: bool, content: Option<AnyElement>, order: &Rc<[Item]>, empty: &Rc<RefCell<BTreeSet<Item>>>, cx: &mut Context<Details>) -> gpui_kit::Stateful<Div> {
        let look = look(cx);
        let (muted, strong, accent) = (fade(look.text_muted, 0.7), look.foreground, look.accent);
        let dragged = self.dragged.filter(|_| cx.has_active_drag());
        let line = dragged.filter(|(from, over)| *over == Some(item) && *from != item).map(|(from, _)| {
            let after = order.iter().position(|other| *other == from) < order.iter().position(|other| *other == item);
            let line = div().absolute().left(px(8.)).right(px(8.)).h(px(2.)).rounded(px(1.)).bg(accent);
            if after { line.bottom(px(-1.)) } else { line.top(px(-1.)) }
        });
        let me = cx.weak_entity();
        let grip = div()
            .id(("grip", item as usize))
            .role(Role::Button)
            .aria_label(format!("Move {} in the card", item.label()))
            .track_focus(&self.grips[&item].clone().tab_stop(true))
            .absolute()
            .top(px(if single { 8. } else { 0. }))
            .left(px(if single { 0. } else { -8. }))
            .flex()
            .w(px(10.))
            .h(px(32.))
            .items_center()
            .justify_center()
            .rounded(radius::SM)
            .text_color(muted)
            .cursor_grab()
            .opacity(0.)
            .group_hover("block", |grip| grip.opacity(1.))
            .focus(|grip| grip.opacity(1.))
            .hover(move |grip| grip.text_color(strong))
            .child(icon("grip-vertical", 12.))
            .on_drag(Dragged(item), move |dragged, _, _, cx| {
                let _ = me.update(cx, |this, cx| {
                    this.dragged = Some((item, None));
                    cx.notify();
                });
                cx.new(|_| dragged.clone())
            })
            .on_key_down(cx.listener(move |this, event: &KeyDownEvent, window, cx| {
                let down = event.keystroke.key == "down";
                if down || event.keystroke.key == "up" {
                    cx.stop_propagation();
                    this.step(item, down, window, cx);
                }
            }));
        let (empty, drew, order) = (empty.clone(), content.is_some(), order.clone());
        let content = div().flex().flex_col().children(content).on_children_prepainted(move |bounds, _, _| {
            if !bounds.iter().any(|bounds| bounds.size.height > px(0.)) {
                empty.borrow_mut().insert(item);
            }
        });
        let shows = drew && !self.empty.contains(&item);
        div()
            .id(("block", item as usize))
            .data("details-item", item.key())
            .group("block")
            .relative()
            .when(dragged.is_some_and(|(from, _)| from == item), |block| block.opacity(0.4))
            .when(shows, |block| block.child(grip))
            .child(content)
            .children(line)
            .on_drag_move(cx.listener(move |this, event: &DragMoveEvent<Dragged>, _, cx| {
                let from = event.drag(cx).0;
                let over = event.bounds.contains(&event.event.position);
                let was = this.dragged.and_then(|(_, over)| over);
                let next = if over { Some(item) } else { was.filter(|was| *was != item) };
                if this.dragged != Some((from, next)) {
                    this.dragged = Some((from, next));
                    cx.notify();
                }
            }))
            .on_drop(cx.listener(move |this, Dragged(from): &Dragged, window, cx| {
                this.dragged = None;
                if *from != item {
                    let next = move_item(&order, *from, item);
                    this.items.update(cx, |items, cx| items.reorder(&next, window, cx));
                }
                cx.notify();
            }))
    }
}

/// The items to show, as a menu.
fn choices(items: &Entity<Items>, menu: Menu, cx: &mut App) -> Menu {
    if !items.read(cx).ready(cx) {
        return menu;
    }
    let chosen = items.read(cx).chosen(cx);
    let rows = chosen.order.iter().map(|&item| {
        let items = items.clone();
        menu::Item::new(item.label()).checked(chosen.visible(item)).on_select(move |window, cx| items.update(cx, |items, cx| items.toggle(item, window, cx)))
    });
    let reset = items.clone();
    menu.items(rows).item(menu::Item::new("Reset to default").on_select(move |window, cx| reset.update(cx, |items, cx| items.reset(window, cx))))
}

impl Render for Details {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Details>) -> impl IntoElement {
        let Some(info) = self.info.clone() else { return div() };
        let inline = self.shown.read(cx).inset > 0.;
        if !std::mem::replace(&mut self.begun, true) && !inline {
            self.first.focus(window, cx);
        }
        let ready = self.items.read(cx).ready(cx);
        let chosen = self.items.read(cx).chosen(cx);
        // Another choice has other heights.
        let now: Vec<Item> = chosen.order.iter().copied().filter(|item| chosen.visible(*item)).collect();
        if now != self.chosen {
            self.chosen = now;
            self.heights = Heights { room: self.heights.room, ..Heights::default() };
        }
        let density = self.heights.density();
        let visible = self.visible(&chosen);
        self.parts.retain(|item, _| visible.contains(item));
        if !visible.contains(&Item::OpenIn) {
            self.open_in = None;
        }
        self.lists.clear();
        let look_ = look(cx);
        let (border, surface, strong, secondary, muted, reduced) = (look_.border, look_.details_surface, look_.foreground, look_.text_secondary, look_.text_muted, fade(look_.border, 0.65));
        let order: Rc<[Item]> = chosen.order.clone().into();
        let empty: Rc<RefCell<BTreeSet<Item>>> = Rc::default();
        let mut nothing = true;
        let mut units = Vec::new();
        for run in runs_of(&visible) {
            let single = group_of(run[0]).is_none();
            let blocks: Vec<_> = run.into_iter().map(|item| (item, self.draw(item, &info, &chosen, &visible, window, cx))).collect();
            let shows = blocks.iter().any(|(item, content)| content.is_some() && !self.empty.contains(item));
            let divided = shows && !nothing;
            nothing &= !shows;
            let blocks: Vec<_> = blocks
                .into_iter()
                .map(|(item, content)| {
                    // A block alone has the room around it inside, where its grip stands.
                    let pads = single && content.is_some() && !self.empty.contains(&item);
                    let content = content.map(|content| {
                        if pads {
                            div().px(px(8.)).pt(px(8.)).pb(px(10.)).child(self.probe(item, content, &empty)).into_any_element()
                        } else if single {
                            self.probe(item, content, &empty).into_any_element()
                        } else {
                            content
                        }
                    });
                    if single { self.block(item, true, content, &order, &Rc::default(), cx) } else { self.block(item, false, content, &order, &empty, cx) }
                })
                .collect();
            let unit = div().flex().flex_col().when(divided, |unit| unit.border_t_1().border_color(reduced));
            units.push(unit.when(shows && !single, |unit| unit.px(px(8.)).pt(px(8.)).pb(px(10.))).children(blocks));
        }
        let bare = (!chosen.visible(Item::Environment)).then(|| div().flex().h(px(40.)).items_center().justify_end().px(px(8.)).pt(px(8.)).child(self.tool_buttons(window, cx)));
        let choose = (nothing && ready).then(|| {
            let (at, items): (Rc<Cell<Bounds<Pixels>>>, _) = (Rc::default(), self.items.clone());
            let measured = at.clone();
            let button = wide_action("choose", "Choose what to show", cx).child(icon("settings-2", 16.).text_color(muted)).child("Choose what to show").on_click(move |_, window, cx| {
                let (bounds, items) = (at.get(), items.clone());
                context_menu::open_named(point(bounds.left(), bounds.bottom()), Some("Show in thread details".into()), move |menu, _, cx| choices(&items, menu, cx), window, cx);
            });
            div().relative().px(px(8.)).pt(px(8.)).pb(px(10.)).child(div().relative().child(canvas(move |bounds, _, _| measured.set(bounds), |_, _, _, _| {}).absolute().inset_0()).child(button))
        });
        let remote = info.command.iter().any(|word| word == "--on");
        let note = remote.then(|| text(div(), 500, 12., 16.).px(px(18.)).pb(px(8.)).text_color(secondary).child("Open this folder on its host to edit local files."));
        // Read once everything in the card has its place.
        let (me, room) = (cx.weak_entity(), Rc::new(Cell::new(0.)));
        let whole = room.clone();
        let content = div().flex().flex_col().children(bare).children(units).children(choose).children(note);
        let content = div().child(content).on_children_prepainted(move |bounds, window, cx| {
            let (me, height, room, empty) = (me.clone(), bounds.first().map_or(0., |bounds| f32::from(bounds.size.height)), room.get(), empty.borrow().clone());
            window.defer(cx, move |_, cx| drop(me.update(cx, |this, cx| this.measured(density, height, room, empty, cx))));
        });
        let menu = self.items.clone();
        let card = crate::look::page::text(div(), 500, 13., 18.)
            .id("thread-details")
            .data("inline", inline)
            .data("density", density.key())
            .role(Role::Region)
            .aria_label("Thread details")
            .group("details")
            .occlude()
            .w(px(280.))
            .max_w_full()
            .max_h_full()
            .overflow_y_scroll()
            .border_1()
            .border_color(border)
            .rounded(radius::XL2)
            .bg(surface)
            .text_color(fade(strong, 0.8))
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                if event.keystroke.key == "escape" {
                    cx.stop_propagation();
                    this.leave(window, cx);
                }
            }))
            .child(content);
        let card = elements::hook(card, Hook::Details, cx);
        let card = context_menu::named_context_menu(card, Some("Show in thread details".into()), move |items, _, cx| choices(&menu, items, cx));
        let top = if inline { 12. } else { 8. };
        div()
            .absolute()
            .inset_0()
            .flex()
            .items_start()
            .justify_end()
            .px(px(12.))
            .pt(px(top))
            .pb(px(20. - top))
            .child(canvas(move |bounds, _, _| whole.set(f32::from(bounds.size.height)), |_, _, _, _| {}).absolute().inset_0())
            .child(card)
    }
}

impl Details {
    /// Notes `item` as empty when what it drew has no height.
    fn probe(&self, item: Item, content: AnyElement, empty: &Rc<RefCell<BTreeSet<Item>>>) -> impl IntoElement + use<> {
        let empty = empty.clone();
        div().flex().flex_col().child(content).on_children_prepainted(move |bounds, _, _| {
            if !bounds.iter().any(|bounds| bounds.size.height > px(0.)) {
                empty.borrow_mut().insert(item);
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_short_window_shows_less_once_each_height_is_known() {
        let of = |room, full, compact| Heights { room, full, compact }.density();
        assert_eq!(of(0., 900., 0.), Density::Full);
        assert_eq!(of(500., 0., 0.), Density::Full);
        assert_eq!(of(500., 500., 0.), Density::Full);
        assert_eq!(of(500., 600., 0.), Density::Compact);
        assert_eq!(of(500., 600., 520.), Density::Essential);
        assert!(!Density::Full.hides(Item::Servers) && Density::Compact.hides(Item::Servers));
        assert!(!Density::Compact.hides(Item::OpenIn) && Density::Essential.hides(Item::OpenIn));
    }

    #[test]
    fn neighbors_of_one_group_share_a_section_and_one_moved_away_starts_another() {
        assert_eq!(runs_of(&Item::defaults()).iter().map(Vec::len).collect::<Vec<_>>(), [2, 6, 1, 1, 1, 1, 1, 4]);
        assert_eq!(runs_of(&[Item::Environment, Item::Tasks, Item::Scripts]), [[Item::Environment], [Item::Tasks], [Item::Scripts]]);
    }

    #[test]
    fn a_models_provider_stands_before_its_account_and_else_in_its_id() {
        let config = |value: &str, description: &str| {
            let option = serde_json::json!({"id": "model", "name": "Model", "category": "model", "current": value, "choices": [{"value": value, "name": value, "description": description}]});
            provider_of(&[serde_json::from_value(option).unwrap()])
        };
        assert_eq!(config("opus", "anthropic · work · 200k"), "anthropic");
        assert_eq!(config("openai/gpt", "The best one"), "openai");
        assert_eq!(config("gpt", ""), "Models");
        assert_eq!(provider_of(&[]), "");
    }
}
