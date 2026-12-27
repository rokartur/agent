//! What the card of thread details shows and in which order (`thread-details-prefs.ts`), and the popover that chooses it
//! (`thread-details-items.tsx`). Kept on this device under `sidebar` in `settings.json`, as the web kept it.

use std::collections::{BTreeMap, HashSet};
use std::sync::Mutex;

use ade_host::forge::ForgeSettings;
use ade_host::sidebar::views::{ViewsState, sidebar_views_set_pref};
use gpui_kit::base::ScrollbarAxis;
use gpui_kit::prelude::*;
use gpui_kit::{App, Context, Entity, EventEmitter, Global, Render, Role, SharedString, Subscription, Window, div, px};
use serde_json::{Map, Value, json};

use super::parts::action;
use crate::host;
use crate::look::{look, radius, text};
use crate::query::{self, Held};
use crate::ui::data;
use crate::ui::icons::icon;
use crate::ui::kit::button::{Button, Variant};
use crate::ui::kit::checkbox::Checkbox;
use crate::ui::kit::popover::{Align, Popover};
use crate::ui::kit::scroll_area::ScrollArea;
use crate::ui::kit::toast_stack::{self, Toast};
use crate::ui::thread::controls::plain_button;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Item {
    Environment,
    OpenIn,
    Workspace,
    Branch,
    GitActions,
    Repositories,
    Changes,
    Scripts,
    Servers,
    Automations,
    Lineage,
    SideChats,
    Tasks,
    Usage,
    Context,
    MachineLoad,
    Pace,
}

use Item::*;

/// In the order they have by themselves, with their names in `settings.json` and on the screen.
const ITEMS: [(Item, &str, &str); 17] = [
    (Environment, "environment", "Environment"),
    (OpenIn, "openIn", "Open in editor"),
    (Workspace, "workspace", "Local checkout or worktree"),
    (Branch, "branch", "Branch and pull request"),
    (GitActions, "gitActions", "Git actions"),
    (Repositories, "repositories", "Repositories"),
    (Changes, "changes", "Changes"),
    (Scripts, "scripts", "Project actions"),
    (Servers, "servers", "Servers"),
    (Automations, "automations", "Automations"),
    (Lineage, "lineage", "Lineage"),
    (SideChats, "sideChats", "Side chats"),
    (Tasks, "tasks", "Agent tasks"),
    (Usage, "usage", "Usage limits"),
    (Context, "context", "Context window"),
    (MachineLoad, "machineLoad", "Machine load"),
    (Pace, "pace", "Speed and cache"),
];

const ORDER: &str = "threadDetailsOrder";
const FLAGS: &str = "threadDetailsItems";

impl Item {
    pub fn defaults() -> Vec<Item> {
        ITEMS.iter().map(|(item, ..)| *item).collect()
    }

    pub fn key(self) -> &'static str {
        ITEMS[self as usize].1
    }

    pub fn label(self) -> &'static str {
        ITEMS[self as usize].2
    }

    fn of(key: &str) -> Option<Item> {
        ITEMS.iter().find(|(_, name, _)| *name == key).map(|(item, ..)| *item)
    }

    /// Shows until someone hides it.
    fn by_default(self) -> bool {
        !matches!(self, GitActions | Tasks | MachineLoad | Pace)
    }
}

/// The stored choice, read tolerantly.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Chosen {
    pub order: Vec<Item>,
    /// Every stored name once, those of newer builds too, then what is missing.
    all: Vec<String>,
    pub flags: Map<String, Value>,
    legacy_usage: Option<bool>,
}

impl Chosen {
    pub fn read(raw: &Value) -> Chosen {
        let mut seen = HashSet::new();
        let stored = raw[ORDER].as_array().into_iter().flatten().filter_map(Value::as_str);
        let all: Vec<String> = stored.chain(ITEMS.iter().map(|(_, key, _)| *key)).filter(|key| seen.insert(key.to_string())).map(str::to_string).collect();
        Chosen {
            order: all.iter().filter_map(|key| Item::of(key)).collect(),
            all,
            flags: raw[FLAGS].as_object().cloned().unwrap_or_default(),
            legacy_usage: raw["threadDetailsUsageEnabled"].as_bool(),
        }
    }

    pub fn visible(&self, item: Item) -> bool {
        match self.flags.get(item.key()) {
            None | Some(Value::Null) if item == Usage => self.legacy_usage.unwrap_or(true),
            value => value.and_then(Value::as_bool).unwrap_or(item.by_default()),
        }
    }

    /// `next` in the places of the known names, so that those of newer builds keep theirs.
    pub fn encode(&self, next: &[Item]) -> Vec<String> {
        let mut next = next.iter();
        self.all.iter().map(|key| if Item::of(key).is_some() { next.next().map_or(key.clone(), |item| item.key().into()) } else { key.clone() }).collect()
    }
}

/// `order` with `item` in the place of `over`: after it when it moved down, before it when it moved up.
pub fn move_item(order: &[Item], item: Item, over: Item) -> Vec<Item> {
    let mut next: Vec<Item> = order.iter().copied().filter(|other| *other != item).collect();
    let at = order.iter().position(|other| *other == over).unwrap_or(next.len());
    next.insert(at.min(next.len()), item);
    next
}

/// What was chosen here and is not in `settings.json` yet, by its key.
#[derive(Default)]
struct Pending(BTreeMap<String, Value>);

impl Global for Pending {}

/// The writes that wait: whoever comes to write takes the latest of each key, so that no older one ends last.
static WAITING: Mutex<BTreeMap<String, Value>> = Mutex::new(BTreeMap::new());
/// Held by the one who writes.
static WRITING: Mutex<()> = Mutex::new(());

/// Something of the choice changed.
pub struct Chose;

/// The choice, shared by the card and the popover.
pub struct Items {
    views: Held<ViewsState>,
    forge: Held<ForgeSettings>,
    _heard: [Subscription; 3],
}

impl EventEmitter<Chose> for Items {}

impl Items {
    pub fn new(cx: &mut Context<Items>) -> Items {
        let views = data::views(cx);
        let forge = query::blocking("forge-settings", |app| ade_host::forge::forge_settings(app.state()), cx);
        cx.default_global::<Pending>();
        let heard = [
            cx.observe(&*views, |_: &mut Items, views, cx| {
                // What `settings.json` has by now needs no holding here.
                let stored = views.read(cx).data.clone().filter(|_| !views.read(cx).loading);
                if let Some(stored) = stored.filter(|stored| cx.global::<Pending>().0.iter().any(|(key, value)| stored.prefs[key] == *value)) {
                    cx.global_mut::<Pending>().0.retain(|key, value| stored.prefs[key.as_str()] != *value);
                }
                cx.emit(Chose);
                cx.notify();
            }),
            cx.observe(&*forge, |_, _, cx| cx.notify()),
            cx.observe_global::<Pending>(|_, cx| {
                cx.emit(Chose);
                cx.notify();
            }),
        ];
        Items { views, forge, _heard: heard }
    }

    pub fn ready(&self, cx: &App) -> bool {
        self.views.data(cx).is_some()
    }

    pub fn chosen(&self, cx: &App) -> Chosen {
        let mut raw = self.views.data(cx).map(|views| views.prefs.clone()).unwrap_or_default();
        if let Some(pending) = cx.try_global::<Pending>().filter(|pending| !pending.0.is_empty()) {
            if !raw.is_object() {
                raw = json!({});
            }
            raw.as_object_mut().unwrap().extend(pending.0.clone());
        }
        let mut chosen = Chosen::read(&raw);
        // Before this card had them, the Git actions were a setting of the forge.
        if !chosen.flags.get(GitActions.key()).is_some_and(Value::is_boolean) {
            let shown = self.forge.data(cx).is_some_and(|settings| settings.git_actions_shown);
            chosen.flags.insert(GitActions.key().into(), shown.into());
        }
        chosen
    }

    fn save(&self, patch: Vec<(&'static str, Value)>, window: &mut Window, cx: &mut App) {
        let patch: BTreeMap<String, Value> = patch.into_iter().map(|(key, value)| (key.to_string(), value)).collect();
        WAITING.lock().unwrap().extend(patch.clone());
        cx.default_global::<Pending>().0.extend(patch);
        let saved = host::blocking(
            |app| {
                let _alone = WRITING.lock().unwrap();
                let writes = std::mem::take(&mut *WAITING.lock().unwrap());
                writes.into_iter().try_for_each(|(key, value)| sidebar_views_set_pref(app.state(), key, value))
            },
            cx,
        );
        window
            .spawn(cx, async move |cx| {
                let saved = saved.await;
                let _ = cx.update(|window, cx| {
                    if let Err(error) = saved {
                        cx.default_global::<Pending>().0.clear();
                        toast_stack::show(Toast::warning("Could not save thread details").description(error), window, cx);
                    }
                    query::invalidate(data::VIEWS, cx);
                });
            })
            .detach();
    }

    pub fn toggle(&self, item: Item, window: &mut Window, cx: &mut App) {
        let chosen = self.chosen(cx);
        let mut flags = chosen.flags.clone();
        flags.insert(item.key().into(), (!chosen.visible(item)).into());
        self.save(vec![(FLAGS, flags.into())], window, cx);
    }

    pub fn reorder(&self, next: &[Item], window: &mut Window, cx: &mut App) {
        let order = self.chosen(cx).encode(next);
        self.save(vec![(ORDER, order.into())], window, cx);
    }

    pub fn reset(&self, window: &mut Window, cx: &mut App) {
        let chosen = self.chosen(cx);
        let mut flags = chosen.flags.clone();
        flags.extend(ITEMS.iter().map(|(item, key, _)| (key.to_string(), item.by_default().into())));
        self.save(vec![(ORDER, chosen.encode(&Item::defaults()).into()), (FLAGS, flags.into())], window, cx);
    }
}

/// An item in the hand, over the list of the popover or the card.
#[derive(Clone)]
pub struct Dragged(pub Item);

impl Render for Dragged {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Dragged>) -> impl IntoElement {
        let look = look(cx);
        text(div(), 500, 13., 18.)
            .px(px(10.))
            .py(px(6.))
            .rounded(radius::LG)
            .border_1()
            .border_color(look.border)
            .bg(look.surface_raised)
            .text_color(look.foreground)
            .opacity(0.9)
            .child(self.0.label())
    }
}

/// The button that opens the choice of items: an icon in the card, a word in the settings.
pub fn customize(items: &Entity<Items>, settings: bool, cx: &App) -> Popover {
    let (ready, secondary) = (items.read(cx).ready(cx), look(cx).text_secondary);
    let items = items.clone();
    let hover = super::parts::hover(cx);
    Popover::new("customize-details")
        .align(Align::End)
        .trigger(move |trigger| {
            if settings {
                return Button::new("customize").variant(Variant::Ghost).disabled(!ready).track_focus(&trigger.focus).label("Customize").name("Customize thread details").into_any_element();
            }
            let button = action("customize", "Customize thread details", hover).flex_none().text_color(secondary).disabled(!ready).track_focus(&trigger.focus);
            crate::ui::kit::tooltip::tip(button.child(icon("settings-2", 16.)), "Customize".into()).into_any_element()
        })
        .content(move |_, window, cx| list(&items, window, cx))
        .name("Customize thread details")
        .w(px(320.))
        .max_w(gpui_kit::relative(0.9))
        .p(px(8.))
}

fn list(items: &Entity<Items>, window: &mut Window, cx: &mut App) -> impl IntoElement + use<> {
    let chosen = items.read(cx).chosen(cx);
    let (muted, surface) = (look(cx).surface_muted, look(cx).surface);
    let order = chosen.order.clone();
    let last = order.len().saturating_sub(1);
    let rows: Vec<_> = order
        .iter()
        .enumerate()
        .map(|(index, &item)| {
            let toggled = items.clone();
            let check = Checkbox::new(item.key(), chosen.visible(item)).label(item.label()).on_change(move |_, window, cx| toggled.update(cx, |items, cx| items.toggle(item, window, cx)));
            let moves = [(-1i32, "up", "chevron-up"), (1, "down", "chevron-down")].map(|(offset, way, glyph)| {
                let to = index.checked_add_signed(offset as isize).filter(|to| *to <= last);
                let (items, order) = (items.clone(), order.clone());
                plain_button((way, index), format!("Move {} {way}", item.label()))
                    .rounded(radius::SM)
                    .p(px(6.))
                    .hover(move |button| button.bg(surface))
                    .disabled(to.is_none())
                    .when(to.is_none(), |button| button.opacity(0.3))
                    .child(icon(glyph, 14.))
                    .on_click(move |_, window, cx| {
                        if let Some(to) = to {
                            let next = move_item(&order, item, order[to]);
                            items.update(cx, |items, cx| items.reorder(&next, window, cx));
                        }
                    })
            });
            let (dropped, order) = (items.clone(), order.clone());
            div()
                .id(("item", index))
                .data("details-option", item.key())
                .role(Role::ListItem)
                .aria_label(item.label())
                .flex()
                .items_center()
                .gap(px(4.))
                .px(px(4.))
                .rounded(radius::SM)
                .cursor_grab()
                .hover(move |row| row.bg(muted))
                .on_drag(Dragged(item), |dragged, _, _, cx| cx.new(|_| dragged.clone()))
                .on_drop(move |Dragged(from): &Dragged, window, cx| {
                    if *from != item {
                        let next = move_item(&order, *from, item);
                        dropped.update(cx, |items, cx| items.reorder(&next, window, cx));
                    }
                })
                .child(div().flex_1().flex().items_center().min_h(px(32.)).child(check))
                .children(moves)
        })
        .collect();
    let reset = items.clone();
    let reset = plain_button("reset", "Reset to defaults")
        .w_full()
        .rounded(radius::SM)
        .p(px(6.))
        .hover(move |button| button.bg(muted))
        .child("Reset to defaults")
        .on_click(move |_, window, cx| reset.update(cx, |items, cx| items.reset(window, cx)));
    let highest = (window.viewport_size().height * 0.6).min(px(512.));
    let area = ScrollArea::plain("items", ScrollbarAxis::Vertical).name("Thread details items").max_h(highest).child(div().flex().flex_col().children(rows));
    text(div(), 400, 14., 20.)
        .flex()
        .flex_col()
        .gap(px(8.))
        .child(div().px(px(4.)).font_weight(gpui_kit::FontWeight::MEDIUM).child(SharedString::from("Customize thread details")))
        .child(area)
        .child(reset)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_item_is_kept_and_the_names_of_newer_builds_keep_their_places() {
        let chosen = Chosen::read(&json!({
            "threadDetailsOrder": ["unknown", "context", "usage", "context", "future", 42],
            "threadDetailsItems": {"future": false, "unknown": true, "context": true},
        }));
        assert_eq!(chosen.order.len(), 17);
        assert_eq!(chosen.order[..3], [Context, Usage, Environment]);
        assert_eq!(chosen.encode(&Item::defaults())[..5], ["unknown", "environment", "openIn", "future", "workspace"]);
        assert_eq!((chosen.flags["future"].clone(), chosen.flags["unknown"].clone()), (json!(false), json!(true)));
        assert!(chosen.visible(Context));
    }

    #[test]
    fn an_items_own_choice_goes_before_the_old_one_of_usage_and_a_wrong_value_before_none() {
        assert!(Chosen::read(&json!({"threadDetailsUsageEnabled": true})).visible(Usage));
        assert!(!Chosen::read(&json!({"threadDetailsUsageEnabled": false})).visible(Usage));
        assert!(!Chosen::read(&json!({"threadDetailsUsageEnabled": true, "threadDetailsItems": {"usage": false}})).visible(Usage));
        let chosen = Chosen::read(&json!({"threadDetailsItems": {"environment": 0, "usage": "no"}, "threadDetailsOrder": 42}));
        assert_eq!(chosen.order, Item::defaults());
        assert!(chosen.visible(Environment) && chosen.visible(Usage));
        assert_eq!(chosen.order.iter().copied().filter(|item| !chosen.visible(*item)).collect::<Vec<_>>(), [GitActions, Tasks, MachineLoad, Pace]);
    }

    #[test]
    fn an_item_lands_after_one_it_moves_down_to_and_before_one_it_moves_up_to() {
        let order = [Environment, Workspace, OpenIn];
        assert_eq!(move_item(&order, Environment, OpenIn), [Workspace, OpenIn, Environment]);
        assert_eq!(move_item(&order, OpenIn, Environment), [OpenIn, Environment, Workspace]);
    }

    #[test]
    fn the_items_are_in_the_order_of_their_numbers() {
        assert!(ITEMS.iter().enumerate().all(|(at, (item, ..))| *item as usize == at));
    }
}
