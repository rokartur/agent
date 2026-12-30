//! `@rokartur/ui/menu`: a menu of commands, choices and submenus beside its trigger. `dropdown_menu` and `context_menu`
//! are the same menu in another dress, so its rows and keys are here for the three.
//!
//! ```ignore
//! Menu::new("more")
//!     .trigger(|trigger| Button::new("open").track_focus(&trigger.focus).icon("ellipsis", 16.).name("More"))
//!     .content(|items, _, _| {
//!         items
//!             .item(Item::new("Rename").icon("pencil").on_select(|window, cx| …))
//!             .submenu(Item::new("Sort by"), |items, _, _| items.item(Item::new("Name").checked(true)))
//!             .separator()
//!             .item(Item::new("Delete").icon("delete").danger())
//!     })
//! ```

use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui_kit::base::ScrollbarAxis;
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Bounds, Context, ElementId, Entity, FocusHandle, HoverListenerMode, Keystroke, MouseMoveEvent, Pixels, Point, Role, ScrollHandle, SharedString, StyleRefinement, Task, Toggled,
    WeakEntity, Window, div, px,
};

pub use super::overlay::{Align, Side, Trigger};
use super::overlay::{Anchored, Change, Floating, GROW, Initial, Kind, Motion, Opens, Place, Popup, Pose, Start, dragged};
use super::scroll_area::{Kind as Bars, Scrollbars};
use super::{focus_ring, focus_visible, motion, tooltip};
use crate::look::page::length;
use crate::look::{duration, fade, floating, look, mix, radius, raised, text};
use crate::ui::icons::icon;
use crate::ui::popup;

type Select = Rc<dyn Fn(&mut Window, &mut App)>;
pub(super) type Build = Rc<dyn Fn(Items, &mut Window, &mut App) -> Items>;

/// Whose rows and panel a menu has.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Dress {
    Menu,
    Dropdown,
    Context,
}

/// A row that is chosen. What the web wrote in its `className` is written over it with the style methods.
pub struct Item {
    name: SharedString,
    icon: Option<AnyElement>,
    children: Vec<AnyElement>,
    shortcut: Option<SharedString>,
    /// The letter that chooses it at once.
    letter: Option<&'static str>,
    tip: Option<SharedString>,
    danger: bool,
    disabled: bool,
    checked: Option<bool>,
    /// It is one of a group of which one is on.
    one_of: bool,
    /// A context menu puts no sign where it has no icon.
    plain: bool,
    value: Option<SharedString>,
    stays: bool,
    select: Option<Select>,
    style: StyleRefinement,
}

impl Item {
    /// `name` is its text, what typing finds it by and what a screen reader says.
    pub fn new(name: impl Into<SharedString>) -> Item {
        Item {
            name: name.into(),
            icon: None,
            children: Vec::new(),
            shortcut: None,
            letter: None,
            tip: None,
            danger: false,
            disabled: false,
            checked: None,
            one_of: false,
            plain: false,
            value: None,
            stays: false,
            select: None,
            style: StyleRefinement::default(),
        }
    }

    /// The icon before its text, by Lucide name.
    pub fn icon(self, name: &str) -> Item {
        self.leading(icon(name, 16.))
    }

    pub fn plain(mut self) -> Item {
        self.plain = true;
        self
    }

    /// Something else in the icon's place.
    pub fn leading(mut self, element: impl IntoElement) -> Item {
        self.icon = Some(element.into_any_element());
        self
    }

    /// The keys that do the same, at its end.
    pub fn shortcut(mut self, keys: impl Into<SharedString>) -> Item {
        self.shortcut = Some(keys.into());
        self
    }

    /// The letter at its end chooses it while the menu is open; typing finds no rows in a menu with such letters.
    pub fn letter(mut self, letter: &'static str) -> Item {
        self.letter = Some(letter);
        self.shortcut(letter)
    }

    /// What it says under the pointer.
    pub fn tip(mut self, tip: impl Into<SharedString>) -> Item {
        self.tip = Some(tip.into());
        self
    }

    pub fn danger(mut self) -> Item {
        self.danger = true;
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Item {
        self.disabled = disabled;
        self
    }

    /// A choice that is on or off, or one of a group.
    pub fn checked(mut self, checked: bool) -> Item {
        self.checked = Some(checked);
        self
    }

    /// One of a group of which only one is on (`DropdownMenuRadioItem`).
    pub fn chosen(mut self, chosen: bool) -> Item {
        self.one_of = true;
        self.checked(chosen)
    }

    /// What it stands for where a menu chooses a value: the end to end tests find it by that.
    pub fn value(mut self, value: impl Into<SharedString>) -> Item {
        self.value = Some(value.into());
        self
    }

    /// The menu stays open when it is chosen.
    pub fn stays_open(mut self) -> Item {
        self.stays = true;
        self
    }

    pub fn on_select(mut self, select: impl Fn(&mut Window, &mut App) + 'static) -> Item {
        self.select = Some(Rc::new(select));
        self
    }
}

/// Children stand in place of the icon and the text.
impl ParentElement for Item {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl Styled for Item {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

// A menu is built when it opens and holds a few of them.
#[allow(clippy::large_enum_variant)]
enum Row {
    Item(Item),
    Submenu(Item, Build),
    Label(SharedString),
    Separator,
    Other(AnyElement),
}

/// What a menu shows. The style methods write over its panel.
pub struct Items {
    rows: Vec<Row>,
    style: StyleRefinement,
}

impl Items {
    pub(super) fn new() -> Items {
        Items { rows: Vec::new(), style: StyleRefinement::default() }
    }

    pub fn item(mut self, item: Item) -> Items {
        self.rows.push(Row::Item(item));
        self
    }

    pub fn items(mut self, items: impl IntoIterator<Item = Item>) -> Items {
        self.rows.extend(items.into_iter().map(Row::Item));
        self
    }

    /// A row that opens another menu beside it. With `on_select` a click chooses the row itself, and the pointer resting on
    /// it or the right arrow opens the other menu.
    pub fn submenu(mut self, item: Item, content: impl Fn(Items, &mut Window, &mut App) -> Items + 'static) -> Items {
        self.rows.push(Row::Submenu(item, Rc::new(content)));
        self
    }

    /// The name of the rows under it.
    pub fn label(mut self, text: impl Into<SharedString>) -> Items {
        self.rows.push(Row::Label(text.into()));
        self
    }

    pub fn separator(mut self) -> Items {
        self.rows.push(Row::Separator);
        self
    }

    /// Something that is not a row and is never chosen.
    pub fn other(mut self, element: impl IntoElement) -> Items {
        self.rows.push(Row::Other(element.into_any_element()));
        self
    }
}

impl FluentBuilder for Items {}

impl Styled for Items {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

/// Finds a row by the first letters typed in half a second; one letter again and again steps through its rows.
#[derive(Default)]
pub(super) struct Typing {
    typed: String,
    last: String,
    stepping: bool,
    at: Option<Instant>,
}

impl Typing {
    /// Whether letters were typed just now: Space is one of them then.
    pub fn active(&self, now: Instant) -> bool {
        !self.typed.is_empty() && self.at.is_some_and(|at| now.duration_since(at) < Duration::from_millis(500))
    }

    pub fn find(&mut self, letter: &str, names: &[SharedString], current: Option<usize>, now: Instant) -> Option<usize> {
        if !self.active(now) {
            *self = Typing::default();
        }
        if letter == " " && self.typed.is_empty() {
            return None;
        }
        self.at = Some(now);
        let letter = fold(letter);
        self.stepping = letter == self.last && (self.stepping || self.typed.chars().count() == 1);
        self.last = letter.clone();
        self.typed += &letter;
        let scan = |prefix: &str, start: usize| (0..names.len()).map(|step| (start + step) % names.len()).find(|index| fold(&names[*index]).trim().starts_with(prefix));
        let (here, after) = (current.unwrap_or(0), current.map_or(0, |current| current + 1));
        if self.stepping {
            return scan(&self.typed, here).or_else(|| scan(&letter, after));
        }
        scan(&self.typed, if self.typed.chars().count() == 1 { after } else { here })
    }
}

/// Lower case without the marks over Latin letters, so that "z" finds "Żółty".
fn fold(text: &str) -> String {
    const MARKED: [(&str, char); 14] = [
        ("àáâãäåāăą", 'a'),
        ("çćĉċč", 'c'),
        ("ďđ", 'd'),
        ("èéêëēĕėęě", 'e'),
        ("ĝğġģ", 'g'),
        ("ìíîïĩīĭįı", 'i'),
        ("ĺļľŀł", 'l'),
        ("ñńņňŉ", 'n'),
        ("òóôõöøōŏő", 'o'),
        ("ŕŗř", 'r'),
        ("śŝşš", 's'),
        ("ţťŧ", 't'),
        ("ùúûüũūŭůűų", 'u'),
        ("źżž", 'z'),
    ];
    text.to_lowercase().chars().map(|letter| MARKED.iter().find(|(marked, _)| letter > '\u{7f}' && marked.contains(letter)).map_or(letter, |(_, plain)| *plain)).collect()
}

/// The way from a row to the submenu it opened: the pointer may cross other rows on it.
struct Safe {
    from: Point<Pixels>,
    last: Point<Pixels>,
}

impl Safe {
    fn holds(&mut self, at: Point<Pixels>, submenu: Bounds<Pixels>) -> bool {
        let near = if submenu.left() >= self.from.x { submenu.left() } else { submenu.right() };
        let (top, bottom) = (Point::new(near, submenu.top() - px(8.)), Point::new(near, submenu.bottom() + px(8.)));
        let nearer = (near - at.x).abs() <= (near - self.last.x).abs() + px(1.);
        self.last = at;
        nearer && in_triangle(at, self.from, top, bottom)
    }
}

fn in_triangle(at: Point<Pixels>, a: Point<Pixels>, b: Point<Pixels>, c: Point<Pixels>) -> bool {
    let sign = |a: Point<Pixels>, b: Point<Pixels>| f32::from(at.x - b.x) * f32::from(a.y - b.y) - f32::from(a.x - b.x) * f32::from(at.y - b.y);
    let sides = [sign(a, b), sign(b, c), sign(c, a)];
    !(sides.iter().any(|side| *side < 0.) && sides.iter().any(|side| *side > 0.))
}

/// What a row does, kept from the last frame for the keys.
#[derive(Clone)]
struct Does {
    name: SharedString,
    letter: Option<&'static str>,
    disabled: bool,
    submenu: bool,
    stays: bool,
    chosen: bool,
    select: Option<Select>,
    /// Its place among the panel's children.
    child: usize,
}

/// One panel: the menu, or the submenu of a row of the one before it.
struct Level {
    rows: Vec<Does>,
    focus: Vec<FocusHandle>,
    row: Option<usize>,
    /// Takes effect once the rows are known.
    start: Start,
    /// The row whose submenu is the next level.
    open: Option<usize>,
    scroll: ScrollHandle,
}

impl Level {
    fn new(start: Start) -> Level {
        Level { rows: Vec::new(), focus: Vec::new(), row: None, start, open: None, scroll: ScrollHandle::new() }
    }
}

/// An open menu with its submenus: the row the pointer or the keys are on at each depth.
pub(super) struct Tree {
    popup: WeakEntity<Popup>,
    pub(super) dress: Dress,
    /// What a screen reader calls the menu, where it is not named by what opens it.
    pub name: Option<SharedString>,
    session: usize,
    levels: Vec<Level>,
    /// The submenus on their way out, by the depth and place of the row each opened from.
    leaving: Vec<(usize, usize, Level)>,
    /// The depth that has the keyboard.
    active: usize,
    typing: Typing,
    /// What happens soon at a row, by its depth and place.
    waits: Option<(usize, usize, Task<()>)>,
    safe: Option<Safe>,
    pointer: Point<Pixels>,
}

/// A row's submenu opens this long after the pointer comes to it, and a pointer resting on the way to one chooses the
/// row under it after the same time.
const REST: Duration = Duration::from_millis(100);

impl Tree {
    pub fn new(popup: &Entity<Popup>, dress: Dress) -> Tree {
        Tree {
            popup: popup.downgrade(),
            dress,
            name: None,
            session: 0,
            levels: Vec::new(),
            leaving: Vec::new(),
            active: 0,
            typing: Typing::default(),
            waits: None,
            safe: None,
            pointer: Point::default(),
        }
    }

    /// Starts over when the menu opened again since the last frame.
    pub fn follow(tree: &Entity<Tree>, popup: &Entity<Popup>, cx: &mut App) {
        let (session, start) = (popup.read(cx).session, popup.read(cx).start);
        if tree.read(cx).session != session {
            tree.update(cx, |tree, _| *tree = Tree { session, name: tree.name.take(), levels: vec![Level::new(start)], ..Tree::new(popup, tree.dress) });
        }
        let weak = tree.downgrade();
        let key = move |stroke: &Keystroke, window: &mut Window, cx: &mut App| weak.upgrade().is_some_and(|tree| Tree::key(&tree, stroke, window, cx));
        popup.update(cx, |popup, _| popup.key = Some(Rc::new(key)));
    }

    fn close(&self, window: &mut Window, cx: &mut App) {
        if let Some(popup) = self.popup.upgrade() {
            Popup::close(&popup, window, cx);
        }
    }

    /// Closes the submenu of the panel at `depth`, which then goes out of view.
    fn shut(&mut self, depth: usize) {
        let row = self.levels[depth].open.take();
        let submenu = self.levels.drain(depth + 1..).next();
        if let Some((row, mut submenu)) = row.zip(submenu) {
            submenu.open = None;
            self.leaving.push((depth, row, submenu));
        }
    }

    /// Moves to a row; `None` leaves the menu with no row chosen.
    fn highlight(&mut self, depth: usize, row: Option<usize>, reveal: bool, window: &mut Window, cx: &mut Context<Tree>) {
        // On its way out it leaves the keyboard to what the choice gave it to.
        if self.popup.upgrade().is_none_or(|popup| !popup.read(cx).is_open()) {
            return;
        }
        let Some(level) = self.levels.get_mut(depth) else { return };
        if level.open.is_some() && level.open != row && row.is_some() {
            self.shut(depth);
        }
        let level = &mut self.levels[depth];
        level.row = row;
        self.active = depth;
        match row {
            Some(row) => {
                if let Some(focus) = level.focus.get(row) {
                    focus.clone().focus(window, cx);
                }
                if reveal && let Some(does) = level.rows.get(row) {
                    level.scroll.scroll_to_item(does.child);
                }
            }
            None => {
                if let Some(popup) = self.popup.upgrade() {
                    popup.read(cx).panel.clone().focus(window, cx);
                }
            }
        }
        cx.notify();
    }

    fn open_submenu(&mut self, depth: usize, row: usize, start: Start, cx: &mut Context<Tree>) {
        let Some(level) = self.levels.get_mut(depth) else { return };
        if level.open == Some(row) {
            if start != Start::None
                && let Some(submenu) = self.levels.get_mut(depth + 1)
            {
                submenu.start = start;
            }
        } else {
            self.shut(depth);
            self.leaving.retain(|(over, from, _)| (*over, *from) != (depth, row));
            self.levels[depth].open = Some(row);
            self.levels.push(Level::new(start));
        }
        (self.waits, self.safe) = (None, None);
        cx.notify();
    }

    fn moved(&mut self, depth: usize, row: usize, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Tree>) {
        let moved = std::mem::replace(&mut self.pointer, at) != at;
        let Some(level) = self.levels.get(depth).filter(|level| moved || level.row.is_none()) else { return };
        if level.open.is_some_and(|open| open != row) {
            let submenu = self.popup.upgrade().and_then(|popup| popup.read(cx).layer.as_ref()?.bounds.borrow().get(depth + 1).copied());
            if let Some((safe, submenu)) = self.safe.as_mut().zip(submenu)
                && safe.holds(at, submenu)
            {
                let soon = cx.spawn_in(window, async move |tree, cx| {
                    cx.background_executor().timer(REST).await;
                    let _ = tree.update_in(cx, |tree, window, cx| {
                        tree.safe = None;
                        tree.enter(depth, row, window, cx);
                    });
                });
                self.waits = Some((depth, row, soon));
                return;
            }
        }
        self.enter(depth, row, window, cx);
    }

    /// The pointer is on a row: it is the chosen one, and its submenu opens soon.
    fn enter(&mut self, depth: usize, row: usize, window: &mut Window, cx: &mut Context<Tree>) {
        let level = &self.levels[depth];
        if level.row != Some(row) || self.active != depth {
            self.highlight(depth, Some(row), false, window, cx);
        }
        let level = &self.levels[depth];
        let opens = level.rows.get(row).filter(|does| level.open != Some(row) && does.submenu && !does.disabled);
        self.waits = opens.is_some().then(|| {
            let soon = cx.spawn(async move |tree, cx| {
                cx.background_executor().timer(REST).await;
                // Rows may have come before it meanwhile, and the chosen one is still this one.
                let _ = tree.update(cx, |tree: &mut Tree, cx| {
                    let chosen = tree.levels.get(depth).and_then(|level| level.row.filter(|row| level.rows.get(*row).is_some_and(|does| does.submenu)));
                    if let Some(row) = chosen {
                        tree.open_submenu(depth, row, Start::None, cx);
                    }
                });
            });
            (depth, row, soon)
        });
    }

    fn choose(tree: &Entity<Tree>, depth: usize, row: usize, window: &mut Window, cx: &mut App) {
        let Some(does) = tree.read(cx).levels.get(depth).and_then(|level| level.rows.get(row)).cloned().filter(|does| !does.disabled) else { return };
        if does.submenu && does.select.is_none() {
            tree.update(cx, |tree, cx| tree.open_submenu(depth, row, Start::None, cx));
            return;
        }
        if let Some(select) = does.select {
            select(window, cx);
        }
        if !does.stays
            && let Some(popup) = tree.read(cx).popup.upgrade()
        {
            Popup::close(&popup, window, cx);
        }
    }

    fn key(tree: &Entity<Tree>, stroke: &Keystroke, window: &mut Window, cx: &mut App) -> bool {
        let this = tree.read(cx);
        let depth = this.active;
        let Some(level) = this.levels.get(depth) else { return true };
        // A screen reader may have given a row the keyboard itself.
        let current = level.focus.iter().position(|focus| focus.is_focused(window)).or(level.row);
        let (count, context) = (level.rows.len(), this.dress == Dress::Context);
        let now = cx.background_executor().now();
        let step = |by: isize| {
            // A context menu passes over the rows that are off.
            let stops: Vec<usize> = (0..count).filter(|row| !context || !level.rows[*row].disabled).collect();
            let here = stops.iter().position(|row| Some(*row) == current);
            let next = match (here, by) {
                (Some(here), by) => (here as isize + by).rem_euclid(stops.len() as isize) as usize,
                (None, 1) => 0,
                (None, _) => stops.len().checked_sub(1)?,
            };
            stops.get(next).copied()
        };
        let edge = |last: bool| {
            let mut stops = (0..count).filter(|row| !context || !level.rows[*row].disabled);
            if last { stops.next_back() } else { stops.next() }
        };
        let submenu = current.filter(|row| level.rows[*row].submenu && !level.rows[*row].disabled);
        if stroke.modifiers.platform || stroke.modifiers.control || stroke.modifiers.alt {
            return false;
        }
        let to = match stroke.key.as_str() {
            "down" => step(1),
            "up" => step(-1),
            "home" | "pageup" => edge(false),
            "end" | "pagedown" => edge(true),
            "right" => {
                if let Some(row) = submenu {
                    tree.update(cx, |tree, cx| tree.open_submenu(depth, row, Start::First, cx));
                }
                return true;
            }
            "left" | "escape" => {
                if depth > 0 {
                    // One level closes, and the row that opened it is the chosen one again.
                    tree.update(cx, |tree, cx| {
                        let row = tree.levels[depth - 1].open;
                        tree.shut(depth - 1);
                        tree.highlight(depth - 1, row, true, window, cx);
                    });
                } else if stroke.key == "escape" {
                    let open = level.open;
                    tree.update(cx, |tree, cx| {
                        if open.is_some() {
                            tree.shut(0);
                            cx.notify();
                        } else {
                            tree.close(window, cx);
                        }
                    });
                }
                return true;
            }
            // Tab closes a menu; a dropdown swallows it, as Radix did.
            "tab" => {
                if this.dress == Dress::Menu {
                    tree.update(cx, |tree, cx| tree.close(window, cx));
                }
                return true;
            }
            "enter" => {
                Tree::press(tree, depth, current, submenu, window, cx);
                return true;
            }
            "space" if !this.typing.active(now) => {
                Tree::press(tree, depth, current, submenu, window, cx);
                return true;
            }
            _ => {
                let letter = stroke.key_char.clone().or_else(|| (stroke.key == "space").then(|| " ".into())).filter(|letter| letter.chars().count() == 1);
                let Some(letter) = letter.filter(|_| !context) else { return true };
                if level.rows.iter().any(|does| does.letter.is_some()) {
                    let row = level.rows.iter().position(|does| does.letter.is_some_and(|own| own.eq_ignore_ascii_case(&letter)));
                    if let Some(row) = row {
                        Tree::choose(tree, depth, row, window, cx);
                    }
                    return true;
                }
                let names: Vec<SharedString> = level.rows.iter().map(|does| does.name.clone()).collect();
                let found = tree.update(cx, |tree, _| tree.typing.find(&letter, &names, current, now));
                if found.is_none() && letter == " " {
                    // No row has a space there, so it is the key that chooses.
                    tree.update(cx, |tree, _| tree.typing = Typing::default());
                    Tree::press(tree, depth, current, submenu, window, cx);
                }
                found
            }
        };
        if to.is_some() {
            tree.update(cx, |tree, cx| tree.highlight(depth, to, true, window, cx));
        }
        true
    }

    fn press(tree: &Entity<Tree>, depth: usize, row: Option<usize>, submenu: Option<usize>, window: &mut Window, cx: &mut App) {
        let chooses = |row: usize| tree.read(cx).levels.get(depth).and_then(|level| level.rows.get(row)).is_some_and(|does| does.select.is_some());
        if let Some(row) = submenu.filter(|row| !chooses(*row)) {
            tree.update(cx, |tree, cx| tree.open_submenu(depth, row, Start::First, cx));
        } else if let Some(row) = row {
            Tree::choose(tree, depth, row, window, cx);
        }
    }

    /// Takes the rows of this frame, and gives each its focus handle.
    fn learn(&mut self, depth: usize, rows: Vec<Does>, window: &mut Window, cx: &mut Context<Tree>) {
        let Some(level) = self.levels.get_mut(depth) else { return };
        let names = |rows: &[Does]| rows.iter().map(|does| does.name.clone()).collect::<Vec<_>>();
        let (before, after) = (names(&level.rows), names(&rows));
        if !before.is_empty() && before.len() != after.len() {
            // An entry that came late moves the ones after it: what is chosen, open or has the keyboard goes with its row.
            let to = |row: usize| if after.get(row) == before.get(row) { Some(row) } else { after.iter().position(|name| *name == before[row]) };
            let mut focus: Vec<FocusHandle> = after.iter().map(|_| cx.focus_handle()).collect();
            for (row, held) in level.focus.drain(..).take(before.len()).enumerate() {
                if let Some(to) = to(row) {
                    focus[to] = held;
                }
            }
            level.focus = focus;
            level.row = level.row.and_then(to);
            let open = level.open.and_then(to);
            if level.open.is_some() && open.is_none() {
                level.open = None;
                self.levels.truncate(depth + 1);
            } else {
                level.open = open;
            }
        }
        let level = &mut self.levels[depth];
        while level.focus.len() < rows.len() {
            level.focus.push(cx.focus_handle());
        }
        let start = std::mem::replace(&mut level.start, Start::None);
        let to = match start {
            Start::None => None,
            Start::First => rows.first().map(|_| 0),
            Start::Last => rows.len().checked_sub(1),
            Start::Chosen => rows.iter().position(|row| row.chosen).or(rows.first().map(|_| 0)),
        };
        level.rows = rows;
        if to.is_some() {
            level.row = to;
            // The focus moves once the row it goes to is drawn.
            let tree = cx.entity();
            window.defer(cx, move |window, cx| tree.update(cx, |tree, cx| tree.highlight(depth, to, true, window, cx)));
        }
    }
}

/// The panel of a menu at `depth`, at least as wide as its `anchor`.
pub(super) fn panel(tree: &Entity<Tree>, depth: usize, content: &Build, anchor: Bounds<Pixels>, opacity: f32, window: &mut Window, cx: &mut App) -> AnyElement {
    let Items { rows, style } = content(Items::new(), window, cx);
    let dress = tree.read(cx).dress;
    let does = |item: &Item, submenu: bool, child: usize| Does {
        name: item.name.clone(),
        letter: item.letter,
        disabled: item.disabled,
        submenu,
        stays: item.stays,
        chosen: item.one_of && item.checked == Some(true),
        select: item.select.clone(),
        child,
    };
    let learned = rows.iter().enumerate().flat_map(|(child, row)| match row {
        Row::Item(item) => vec![does(item, false, child)],
        Row::Submenu(item, _) => vec![does(item, true, child)],
        _ => Vec::new(),
    });
    let learned = learned.collect();
    tree.update(cx, |tree, cx| tree.learn(depth, learned, window, cx));
    let Some(level) = tree.read(cx).levels.get(depth) else { return div().into_any_element() };
    let (scroll, focus) = (level.scroll.clone(), tree.read(cx).popup.upgrade().filter(|_| depth == 0).map(|popup| popup.read(cx).panel.clone()));
    let colors = look(cx);
    let (width, padding, shadow) = match dress {
        Dress::Menu if depth > 0 => (px(176.), 4., raised()),
        Dress::Menu => (px(176.).max(anchor.size.width), 4., raised()),
        Dress::Dropdown => (px(192.), 4., raised()),
        Dress::Context => (px(208.), 5., floating()),
    };
    let name = match depth.checked_sub(1).and_then(|over| tree.read(cx).levels.get(over)) {
        // A submenu is called by the row it opened from.
        Some(over) => over.open.and_then(|open| over.rows.get(open)).map(|row| row.name.clone()),
        None => tree.read(cx).name.clone(),
    };
    let mut surface = text(popup(cx), 400, 14., 20.)
        .id(("menu", depth))
        .role(Role::Menu)
        .when_some(name, |surface, name| surface.aria_label(name))
        .key_context("Menu")
        .flex()
        .flex_col()
        .min_w(width)
        .max_w_full()
        .when(dress == Dress::Context, |surface| surface.max_h(px(300.)))
        .rounded(radius::PANEL)
        .border_1()
        .border_color(colors.border)
        .map(|surface| crate::look::glass(surface, cx))
        .p(px(padding))
        .shadow(shadow)
        .fade(opacity)
        .overflow_y_scroll()
        .track_scroll(&scroll);
    let line = if dress == Dress::Menu { fade(colors.border, 0.5) } else { colors.border_subtle };
    let muted = colors.text_muted;
    surface.style().refine(&style);
    let mut index = 0;
    let rows: Vec<AnyElement> = rows
        .into_iter()
        .map(|row| match row {
            Row::Item(item) => {
                index += 1;
                draw(tree, depth, index - 1, item, None, window, cx)
            }
            Row::Submenu(item, content) => {
                index += 1;
                draw(tree, depth, index - 1, item, Some(content), window, cx)
            }
            Row::Label(label) => text(div(), 400, 12., 16.).flex_none().px(px(8.)).pt(px(6.)).pb(px(4.)).text_color(muted).child(label).into_any_element(),
            Row::Separator => div().flex_none().mx(px(-4.)).my(px(4.)).h(px(1.)).bg(line).into_any_element(),
            Row::Other(element) => element,
        })
        .collect();
    let leave = tree.downgrade();
    // In the page the chosen row takes the focus from the menu.
    let itself = dress == Dress::Context && tree.read(cx).levels[depth].row.is_none();
    let ring = focus.as_ref().is_some_and(|focus| itself && focus_visible(focus, window)).then(|| focus_ring(radius::PANEL, 0., 1., cx));
    let surface = surface
        .when_some(focus, |surface, focus| surface.track_focus(&focus))
        // A key does not take the pointer away, and would drop the row it has just chosen.
        .hover_listener_mode(HoverListenerMode::InputModalityIndependent)
        .on_hover(move |hovered, window, cx| {
            let _ = leave.update(cx, |tree, cx| {
                let level = tree.levels.get(depth);
                if !hovered && level.is_some_and(|level| level.row.is_some() && level.open.is_none()) {
                    tree.waits = None;
                    tree.highlight(depth, None, false, window, cx);
                }
            });
        })
        .children(rows);
    // Its rows are cut at its edge, so the scrollbar and the ring stand around it.
    let bars = Scrollbars::new(("menu bars", depth), &scroll, ScrollbarAxis::Vertical, Bars::System);
    div().relative().flex().flex_col().max_w_full().min_h_0().max_h_full().child(surface).child(bars).children(ring).into_any_element()
}

fn draw(tree: &Entity<Tree>, depth: usize, index: usize, item: Item, submenu: Option<Build>, window: &mut Window, cx: &mut App) -> AnyElement {
    let this = tree.read(cx);
    let (dress, level) = (this.dress, &this.levels[depth]);
    let (chosen, open, focus) = (level.row == Some(index), level.open == Some(index), level.focus[index].clone());
    let look = look(cx);
    let menu = dress == Dress::Menu;
    // The icons of a menu have the color of its text, those of the other two the secondary one.
    let (color, tint) = match (item.danger, menu) {
        (true, _) => (look.danger, look.danger),
        (false, true) => (look.foreground, look.foreground),
        (false, false) => (look.foreground, look.text_secondary),
    };
    let back = if item.danger && !menu { mix(look.danger, 0.1, look.surface) } else { look.surface_muted };
    let (muted, foreground, pressed, ground) = (look.text_muted, look.foreground, fade(look.foreground, 0.05), fade(look.foreground, 0.08));
    let leading = match item.icon {
        Some(icon) => Some(icon),
        None if dress == Dress::Context && !item.plain => Some(icon(if item.checked == Some(true) { "check" } else { "ellipsis" }, length(16.)).into_any_element()),
        None => None,
    };
    let leading = leading.map(|icon| div().flex().flex_none().items_center().when(!menu, |slot| slot.w(px(16.)).justify_center()).text_color(tint).child(icon));
    let on = item.checked == Some(true);
    // A dropdown shows the one of a group by its ground, as T3 Code does.
    let lit = on && item.one_of && dress == Dress::Dropdown;
    let mark = on && !lit && dress != Dress::Context;
    let (moved, hovered, clicked, released) = (tree.downgrade(), tree.downgrade(), tree.clone(), tree.clone());
    let disabled = item.disabled;
    let mut row = div()
        .id(("row", index))
        .role(match item.checked {
            Some(_) if dress != Dress::Context && item.one_of => Role::MenuItemRadio,
            Some(_) if dress != Dress::Context => Role::MenuItemCheckBox,
            _ => Role::MenuItem,
        })
        .aria_label(item.name.clone())
        .when_some(item.checked, |row, checked| row.aria_toggled(if checked { Toggled::True } else { Toggled::False }))
        .when(submenu.is_some(), |row| row.aria_expanded(open).data("aria-haspopup", "menu"))
        .when_some(item.value, |row, value| row.data("value", value))
        .track_focus(&focus)
        .relative()
        .flex()
        .flex_none()
        .min_h(px(32.))
        .items_center()
        .gap(px(8.))
        .rounded(radius::CONTROL)
        .pl(px(10.))
        .pr(px(match (menu, item.checked) {
            (true, Some(_)) => 32.,
            (true, None) => 12.,
            _ if mark => 32.,
            _ => 10.,
        }))
        .whitespace_nowrap()
        .text_color(color)
        .when(lit, |row| row.bg(ground))
        .when(chosen || open, |row| row.bg(back))
        .when(disabled, |row| row.aria_disabled(true).opacity(if menu { 0.5 } else { 0.45 }))
        .when(!disabled, |row| row.cursor_pointer())
        .transition_colors(if menu { duration::FAST } else { duration::INSTANT })
        .when(dress == Dress::Context && !disabled, |row| row.active(move |style| style.bg(pressed)));
    row.style().refine(&item.style);
    if !menu {
        // The rows come in one after the other, the first five of them. In a context menu one that is off is there at once.
        let (after, later, off) = if dress == Dress::Dropdown { (18, true, false) } else { (25, false, disabled) };
        let waits = Duration::from_millis(after) * index.min(4) as u32;
        let elapsed = motion::entering(("row comes", index), later, waits + duration::STANDARD, window, cx);
        let come = motion::along(elapsed.saturating_sub(waits), duration::STANDARD, motion::ENTER);
        if come < 1. {
            row = row.when(!off, |row| row.fade(come)).translate(px(0.), px(-2. * (1. - come)));
        }
    }
    let keyed = item.shortcut.is_some();
    let row = row
        .on_mouse_move(move |event: &MouseMoveEvent, window, cx| {
            if menu && disabled {
                return;
            }
            let _ = moved.update(cx, |tree, cx| tree.moved(depth, index, event.position, window, cx));
        })
        .hover_listener_mode(HoverListenerMode::InputModalityIndependent)
        .on_hover(move |inside, window, cx| {
            let at = window.mouse_position();
            let _ = hovered.update(cx, |tree, cx| {
                if *inside {
                    return;
                }
                if tree.levels.get(depth).is_some_and(|level| level.open == Some(index)) {
                    tree.safe = Some(Safe { from: at, last: at });
                } else {
                    // The row the pointer came to may have heard of it first, and waits for its own submenu.
                    tree.waits.take_if(|(at, row, _)| (*at, *row) == (depth, index));
                    // A context menu has no row chosen between its rows; the others keep the last one.
                    if dress == Dress::Context && tree.levels.get(depth).is_some_and(|level| level.row == Some(index)) {
                        tree.highlight(depth, None, false, window, cx);
                    }
                }
            });
        })
        .on_mouse_up(gpui_kit::MouseButton::Left, move |event, window, cx| {
            let pressed = released.read(cx).popup.upgrade().and_then(|popup| popup.read(cx).pressed);
            if pressed.is_some_and(|pressed| dragged(pressed, event.position)) {
                Tree::choose(&released, depth, index, window, cx);
            }
        })
        .on_click(move |_, window, cx| Tree::choose(&clicked, depth, index, window, cx))
        .map(|row| if item.children.is_empty() { row.children(leading).child(item.name) } else { row.children(item.children) })
        .when_some(item.shortcut, |row, keys| row.child(shortcut(keys, menu).text_color(muted)))
        .when(submenu.is_some(), |row| row.child(div().when(!keyed, |end| end.ml_auto()).text_color(muted).child(icon("chevron-right", 14.))))
        .when_some(item.tip, tooltip::tip)
        .when(mark, |row| row.child(div().absolute().right(px(8.)).top_0().bottom_0().flex().items_center().text_color(foreground).child(icon("check", length(16.)))));
    let Some((content, popup)) = submenu.zip(tree.read(cx).popup.upgrade()) else { return row.into_any_element() };
    let at: Rc<Cell<Bounds<Pixels>>> = Rc::default();
    let id = ElementId::NamedInteger("submenu".into(), (depth << 16 | index) as u64);
    let stays = open && popup.read(cx).is_open();
    let pose = Motion::POPUP.sample_popup(&id, stays, window, cx);
    let gone = move |(over, from, _): &(usize, usize, Level)| (*over, *from) == (depth, index);
    if pose.is_none() && tree.read(cx).leaving.iter().any(gone) {
        tree.update(cx, |tree, _| tree.leaving.retain(|submenu| !gone(submenu)));
    }
    let floating = pose.filter(|_| open || tree.read(cx).leaving.iter().any(gone)).map(|Pose { opacity, scale, .. }| {
        let (tree, name) = (tree.clone(), id.clone());
        Floating {
            at: at.clone(),
            place: Place { side: Side::Right, align: Align::Start, offset: 2., align_offset: -5., padding: 12., corner: false },
            popup: popup.clone(),
            depth: depth + 1,
            shift: 0.,
            scale,
            leaves: !stays,
            build: Some(Box::new(move |anchor, window, cx| {
                let place = div().id(name).relative().flex().flex_col().max_w_full().min_h_0().max_h_full();
                if open {
                    return place.child(panel(&tree, depth + 1, &content, anchor, opacity, window, cx)).into_any_element();
                }
                // The place of its level may be another's by now.
                let others = tree.update(cx, |tree, _| {
                    let at = tree.leaving.iter().position(gone)?;
                    let submenu = tree.leaving.remove(at).2;
                    let others = tree.levels.split_off(depth + 1);
                    tree.levels.push(submenu);
                    Some(others)
                });
                let Some(others) = others else { return div().into_any_element() };
                let panel = panel(&tree, depth + 1, &content, anchor, opacity, window, cx);
                tree.update(cx, |tree, _| {
                    if let Some(submenu) = tree.levels.pop() {
                        tree.leaving.push((depth, index, submenu));
                    }
                    tree.levels.extend(others);
                });
                place.child(panel).child(div().absolute().inset_0().occlude()).into_any_element()
            })),
        }
    });
    Anchored { id: None, child: row.into_any_element(), popup, opens: Opens::Never, at, floating, over: None }.into_any_element()
}

/// The keys of a row. A menu's stand apart by the web's `tracking-wider`, which the engine has no property for.
fn shortcut(keys: SharedString, wide: bool) -> gpui_kit::Div {
    let keys = if wide { keys.chars().map(|key| div().pr(px(0.6)).child(key.to_string())).collect() } else { vec![div().child(keys)] };
    text(div(), 400, 12., 16.).flex().ml_auto().children(keys)
}

const DROPDOWN: Motion = Motion { enter: duration::FAST, exit: duration::INSTANT, slide: duration::CONSIDERED, from: 5., to: 2.5, grow: GROW, small: 0.97, shrunk: 0.985 };

/// A menu and the control that opens it.
#[derive(IntoElement)]
pub struct Menu {
    id: ElementId,
    dress: Dress,
    trigger: Option<Box<dyn FnOnce(Trigger) -> AnyElement>>,
    content: Option<Build>,
    place: Place,
    anchor: Option<Bounds<Pixels>>,
    disabled: bool,
    open: Option<bool>,
    starts_chosen: bool,
    change: Option<Change>,
    returns: Option<FocusHandle>,
    springs: Option<bool>,
}

impl Menu {
    pub fn new(id: impl Into<ElementId>) -> Menu {
        Menu {
            id: id.into(),
            dress: Dress::Menu,
            trigger: None,
            content: None,
            place: Place { side: Side::Bottom, align: Align::Start, offset: 6., align_offset: 0., padding: 12., corner: false },
            anchor: None,
            disabled: false,
            open: None,
            starts_chosen: false,
            change: None,
            returns: None,
            springs: None,
        }
    }

    /// Comes and goes as the page's `popup` does, whatever its dress.
    pub fn springs(mut self) -> Menu {
        self.springs = Some(true);
        self
    }

    /// Comes and goes as a dropdown menu does, whatever its dress.
    pub fn slides(mut self) -> Menu {
        self.springs = Some(false);
        self
    }

    pub(super) fn dress(mut self, dress: Dress) -> Menu {
        self.dress = dress;
        self
    }

    /// The control that opens it as it is pressed. It must track the focus handle it is given.
    pub fn trigger<E: IntoElement>(mut self, build: impl FnOnce(Trigger) -> E + 'static) -> Menu {
        self.trigger = Some(Box::new(|trigger| build(trigger).into_any_element()));
        self
    }

    /// Its rows, built again in every frame it is open, so a choice that leaves it open shows at once.
    pub fn content(mut self, content: impl Fn(Items, &mut Window, &mut App) -> Items + 'static) -> Menu {
        self.content = Some(Rc::new(content));
        self
    }

    pub fn side(mut self, side: Side) -> Menu {
        self.place.side = side;
        self
    }

    pub fn align(mut self, align: Align) -> Menu {
        self.place.align = align;
        self
    }

    /// The gap to its trigger, 6 px by default.
    pub fn offset(mut self, offset: f32) -> Menu {
        self.place.offset = offset;
        self
    }

    /// How far it keeps from the window's edges, 12 px by default.
    pub fn padding(mut self, padding: f32) -> Menu {
        self.place.padding = padding;
        self
    }

    /// Stands beside these bounds of the window instead of its trigger.
    pub fn anchor(mut self, bounds: Bounds<Pixels>) -> Menu {
        self.anchor = Some(bounds);
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Menu {
        self.disabled = disabled;
        self
    }

    /// The caller decides whether it is open, and hears from `on_change` when it should not be.
    pub fn open(mut self, open: bool) -> Menu {
        self.open = Some(open);
        self
    }

    /// Whether the keys start on the row that is on, where a command opens the menu and not its trigger.
    pub fn starts_chosen(mut self, starts_chosen: bool) -> Menu {
        self.starts_chosen = starts_chosen;
        self
    }

    pub fn on_change(mut self, change: impl Fn(bool, &mut Window, &mut App) + 'static) -> Menu {
        self.change = Some(Rc::new(change));
        self
    }

    /// Has the focus once it closes, instead of the trigger.
    pub fn return_focus(mut self, focus: &FocusHandle) -> Menu {
        self.returns = Some(focus.clone());
        self
    }
}

impl RenderOnce for Menu {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let state = Popup::of(self.id.clone(), Kind::Menu, window, cx);
        let dress = self.dress;
        let tree = window.use_keyed_state(ElementId::NamedChild(std::sync::Arc::new(self.id.clone()), "tree".into()), cx, |_, _| Tree::new(&state, dress));
        state.update(cx, |popup, _| {
            (popup.loose, popup.returns) = (self.trigger.is_none(), self.returns);
            if self.starts_chosen && !popup.is_open() {
                popup.start = Start::Chosen;
            }
        });
        Popup::sync(&state, self.open, self.change, Initial::Panel, window, cx);
        Tree::follow(&tree, &state, cx);
        let popup = state.read(cx);
        let (open, focus, at) = (popup.is_open(), popup.trigger.clone(), popup.at.clone());
        let motion = if !self.springs.unwrap_or(dress != Dress::Dropdown) { DROPDOWN.sample(&self.id, open, window, cx) } else { Motion::POPUP.sample_popup(&self.id, open, window, cx) };
        let opens = if self.trigger.is_some() && !self.disabled { Opens::Press } else { Opens::Never };
        let child = match self.trigger {
            Some(trigger) => trigger(Trigger { open, focus }),
            None => div().absolute().size_0().into_any_element(),
        };
        let floating = motion.zip(self.content).map(|(Pose { opacity, shift, scale }, content)| Floating {
            at: self.anchor.map_or_else(|| at.clone(), |bounds| Rc::new(Cell::new(bounds))),
            place: self.place,
            popup: state.clone(),
            depth: 0,
            shift,
            scale,
            leaves: false,
            build: Some(Box::new(move |anchor, window, cx| panel(&tree, 0, &content, anchor, opacity, window, cx))),
        });
        Anchored { id: Some(self.id), child, popup: state, opens, at, floating, over: None }
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::{point, size};

    use super::*;

    #[test]
    fn typing_finds_a_row_and_the_same_letter_steps() {
        let names: Vec<SharedString> = ["Rename", "Żółty", "Delete", "Duplicate", "Review notes"].map(Into::into).into();
        let start = Instant::now();
        let mut typing = Typing::default();
        assert_eq!(typing.find("r", &names, None, start), Some(0));
        assert_eq!(typing.find("e", &names, Some(0), start), Some(0));
        assert_eq!(typing.find("v", &names, Some(0), start), Some(4));
        assert_eq!(typing.find("i", &names, Some(4), start), Some(4));
        // A pause starts another word.
        let later = start + Duration::from_secs(1);
        assert!(!typing.active(later));
        assert_eq!(typing.find(" ", &names, Some(4), later), None);
        assert_eq!(typing.find("d", &names, Some(4), later), Some(2));
        assert_eq!(typing.find("d", &names, Some(2), later), Some(3));
        assert_eq!(typing.find("d", &names, Some(3), later), Some(2));
        assert_eq!(typing.find("z", &names, Some(2), later + Duration::from_secs(1)), Some(1));
    }

    #[test]
    fn the_pointer_may_cross_rows_on_its_way_to_the_submenu() {
        let at = |x: f32, y: f32| point(px(x), px(y));
        let submenu = Bounds::new(at(200., 100.), size(px(180.), px(120.)));
        let safe = || Safe { from: at(100., 110.), last: at(100., 110.) };
        assert!(safe().holds(at(150., 140.), submenu));
        assert!(!safe().holds(at(110., 190.), submenu), "it goes down the menu");
        let mut turned = safe();
        assert!(turned.holds(at(160., 130.), submenu));
        assert!(!turned.holds(at(140., 130.), submenu), "it turned back");
    }
}
