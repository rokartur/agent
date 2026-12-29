//! Thread groups: the palette that adds threads to one or makes it, and the editor of its name, icon and color
//! (`sidebar-group-dialogs.tsx`).

use std::ops::Range;
use std::rc::Rc;

use emojis::Emoji;
use gpui_kit::component::input::{self as kit_input, InputEvent, InputState};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, BoxShadow, Context, Div, Entity, Focusable as _, Hsla, Render, Role, ScrollStrategy, SharedString, Subscription, Toggled, UniformListScrollHandle, Window, base, div, px,
    uniform_list,
};
use serde_json::Map;

use super::dialogs::field;
use super::identity;
use super::marks::{GROUP_GLYPHS, group_color, group_mark, is_custom_color};
use super::prefs::ThreadGroup;
use crate::i18n::tr;
use crate::look::{look, radius, text};
use crate::ui::icons::icon;
use crate::ui::kit::button::{Button, Variant};
use crate::ui::kit::command_palette::{CommandPalette, Event, Item, Rows};
use crate::ui::kit::dialog::{Dialog, Handle, Initial};
use crate::ui::kit::popover::{Align, Popover};
use crate::ui::kit::search_field::SearchField;
use crate::ui::kit::segmented_control::SegmentedControl;
use crate::ui::kit::{focus_ring, focus_visible};

type Picked = Rc<dyn Fn(ThreadGroup, &mut Window, &mut App)>;

/// A group that can be picked.
pub struct Known {
    pub group: ThreadGroup,
    pub threads: usize,
    /// The title of its first thread.
    pub first: Option<String>,
}

/// Before the name in the id of the row that makes a group: the field is empty by the time the row runs.
const NEW: &str = "new:";

fn threads(count: usize) -> String {
    if count == 1 { "1 thread".into() } else { format!("{count} threads") }
}

/// The name of a new group that `query` asks for, None when one is called so already.
fn new_name<'a>(query: &'a str, known: &[Known]) -> Option<&'a str> {
    let name = query.trim();
    let taken = known.iter().any(|known| known.group.name.to_lowercase() == name.to_lowercase());
    (!name.is_empty() && !taken).then_some(name)
}

fn items(known: &[Known], query: &str, cx: &App) -> Vec<Item> {
    let mut items: Vec<Item> = (known.iter())
        .map(|Known { group, threads: count, first }| {
            let (own, color) = (group.icon.clone(), group.color.clone());
            let about = [Some(threads(*count)), first.clone()].into_iter().flatten().collect::<Vec<_>>().join(" · ");
            let mark = move |_: &mut Window, cx: &mut App| group_mark(own.as_deref(), color.as_deref(), 13., cx).into_any_element();
            Item::new(group.id.clone(), group.name.clone()).description(Some(about)).group(tr("Groups", cx)).mark(mark)
        })
        .collect();
    if let Some(name) = new_name(query, known) {
        items.push(Item::new(format!("{NEW}{name}"), format!("Create group “{name}”")).group(tr("New", cx)).icon(Some("plus")).pinned());
    }
    items
}

/// Asks for a group of `known`, or for a new one by its name.
pub fn choose(title: &'static str, known: Vec<Known>, on: impl Fn(ThreadGroup, &mut Window, &mut App) + 'static, window: &mut Window, cx: &mut App) {
    let palette = cx.new(|cx| {
        let label = tr("Group name", cx);
        CommandPalette::new(Rows::Plain, tr("Find or create a group…", cx), window, cx).name(label).none(tr("Type a name to create the first group.", cx))
    });
    palette.update(cx, |palette, cx| palette.set_items(items(&known, "", cx), cx));
    let shown = palette.clone();
    let handle = Dialog::new(move |handle: &Handle, _: &mut Window, cx: &mut App| div().when(handle.is_open(cx), |dialog| dialog.child(shown.clone())))
        .fades()
        .name(tr(title, cx))
        .initial_focus(Initial::This(palette.focus_handle(cx)))
        .w(px(576.))
        .max_w(window.viewport_size().width * 0.9)
        .open(window, cx);
    window
        .subscribe(&palette, cx, move |palette, event: &Event, window, cx| match event {
            Event::Query(query) => palette.update(cx, |palette, cx| palette.set_items(items(&known, query, cx), cx)),
            Event::Choose(id) => {
                let picked = match id.strip_prefix(NEW) {
                    Some(name) => Some(ThreadGroup { id: ade_host::ipc::new_id(), name: name.into(), icon: None, color: None, collapsed: false, extra: Map::new() }),
                    None => known.iter().find(|known| known.group.id == id.as_ref()).map(|known| known.group.clone()),
                };
                handle.close(window, cx);
                if let Some(group) = picked {
                    on(group, window, cx);
                }
            }
            Event::Close => handle.close(window, cx),
            Event::Back => {}
        })
        .detach();
}

/// Where a group's icon comes from.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Tab {
    Icons,
    Emoji,
    Monogram,
}

const TABS: [(Tab, &str); 3] = [(Tab::Icons, "Icons"), (Tab::Emoji, "Emoji"), (Tab::Monogram, "Monogram")];

fn tab_of(icon: Option<&str>) -> Tab {
    match icon {
        None => Tab::Icons,
        Some(icon) if icon.starts_with("iconly:") => Tab::Icons,
        Some(icon) if icon.chars().all(char::is_alphanumeric) => Tab::Monogram,
        Some(_) => Tab::Emoji,
    }
}

/// What a group's icon can be picked from.
#[derive(Clone, Copy)]
enum Symbol {
    Glyph(&'static str),
    Emoji(&'static Emoji),
}

impl Symbol {
    fn stored(self) -> String {
        match self {
            Symbol::Glyph(name) => format!("iconly:{name}"),
            Symbol::Emoji(emoji) => emoji.as_str().into(),
        }
    }

    fn label(self) -> SharedString {
        match self {
            Symbol::Glyph(name) => format!("Use {name} icon").into(),
            Symbol::Emoji(emoji) => emoji.name().to_string().into(),
        }
    }
}

/// The glyphs of a category, or all of them; a query is asked of all.
fn glyphs(category: Option<usize>, query: &str) -> Vec<Symbol> {
    let words = query.trim().to_lowercase();
    let listed = GROUP_GLYPHS.iter().enumerate().filter(|(at, _)| !words.is_empty() || category.is_none_or(|category| category == *at));
    listed.flat_map(|(_, (_, names))| *names).filter(|name| name.replace('-', " ").contains(&words)).map(|name| Symbol::Glyph(name)).collect()
}

/// The emoji of a category; a query is asked of all.
fn emoji(category: usize, query: &str) -> Vec<Symbol> {
    let words = query.trim().to_lowercase();
    let group = emojis::Group::iter().nth(category);
    let answers = |emoji: &&Emoji| match words.is_empty() {
        true => Some(emoji.group()) == group,
        false => emoji.name().to_lowercase().contains(&words) || emoji.shortcodes().any(|code| code.replace('_', " ").contains(&words)),
    };
    // Emoji 16 came with macOS 15.4: an older one draws a box for them.
    emojis::iter().filter(|emoji| emoji.emoji_version().major() <= 15).filter(answers).map(Symbol::Emoji).collect()
}

fn emoji_category(group: emojis::Group) -> &'static str {
    match group {
        emojis::Group::SmileysAndEmotion => "Smileys",
        emojis::Group::PeopleAndBody => "People",
        emojis::Group::AnimalsAndNature => "Nature",
        emojis::Group::FoodAndDrink => "Food",
        emojis::Group::TravelAndPlaces => "Travel",
        emojis::Group::Activities => "Activities",
        emojis::Group::Objects => "Objects",
        emojis::Group::Symbols => "Symbols",
        emojis::Group::Flags => "Flags",
    }
}

fn is_monogram(letters: &str) -> bool {
    letters.chars().count() <= 2 && letters.chars().all(char::is_alphanumeric)
}

/// The editor's width and what stands beside its grid: the categories, a line, the padding and the dialog's border.
const WIDTH: f32 = 560.;
const BESIDE: f32 = 112. + 1. + 16. + 2.;
const CELL: f32 = 36.;

struct Editor {
    dialog: Option<Handle>,
    group: ThreadGroup,
    threads: usize,
    icon: Option<String>,
    color: Option<String>,
    tab: Tab,
    glyphs: Option<usize>,
    emoji: usize,
    unnamed: bool,
    name: Entity<InputState>,
    monogram: Entity<InputState>,
    custom: Entity<InputState>,
    query: Entity<InputState>,
    scroll: UniformListScrollHandle,
    on: Picked,
    _heard: [Subscription; 4],
}

/// Edits how a group of so many threads is called and looks.
pub fn edit(group: ThreadGroup, count: usize, on: impl Fn(ThreadGroup, &mut Window, &mut App) + 'static, window: &mut Window, cx: &mut App) {
    let title = format!("Edit group · {}", threads(count));
    let editor = cx.new(|cx| Editor::new(group, count, Rc::new(on), window, cx));
    let shown = editor.clone();
    let dialog = Dialog::new(move |_, _, _| shown.clone()).name(title).w(px(WIDTH)).open(window, cx);
    editor.update(cx, |editor, _| editor.dialog = Some(dialog));
}

impl Editor {
    fn new(group: ThreadGroup, threads: usize, on: Picked, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let (icon, color) = (group.icon.clone(), group.color.clone());
        let tab = tab_of(icon.as_deref());
        let monogram = icon.clone().filter(|_| tab == Tab::Monogram).unwrap_or_default();
        let custom = color.clone().filter(|color| is_custom_color(color)).unwrap_or_default();
        let (label, letters, search) = (tr("Group name", cx), tr("Up to two letters", cx), tr("Search icons", cx));
        let name = cx.new(|cx| InputState::new(window, cx).placeholder(label).default_value(group.name.clone()));
        let monogram = cx.new(|cx| InputState::new(window, cx).placeholder(letters).default_value(monogram).validate(|text, _| is_monogram(text)));
        let custom = cx.new(|cx| InputState::new(window, cx).placeholder("#rrggbb").default_value(custom));
        let query = cx.new(|cx| InputState::new(window, cx).placeholder(search));
        let heard = [
            cx.subscribe_in(&name, window, |editor, _, event: &InputEvent, window, cx| editor.typed(event, window, cx, |editor, _| editor.unnamed = false)),
            cx.subscribe_in(&monogram, window, |editor, field, event: &InputEvent, window, cx| {
                let letters = field.read(cx).value().to_string();
                editor.typed(event, window, cx, |editor, _| editor.icon = Some(letters).filter(|letters| !letters.is_empty()));
            }),
            cx.subscribe_in(&custom, window, |editor, field, event: &InputEvent, window, cx| {
                let color = format!("#{}", field.read(cx).value().trim().trim_start_matches('#').to_lowercase());
                editor.typed(event, window, cx, |editor, _| {
                    if is_custom_color(&color) {
                        editor.color = Some(color);
                    }
                });
            }),
            cx.subscribe_in(&query, window, |editor, _, event: &InputEvent, _, cx| {
                if let InputEvent::Change = event {
                    editor.scroll.scroll_to_item(0, ScrollStrategy::Top);
                }
                cx.notify();
            }),
        ];
        let scroll = UniformListScrollHandle::new();
        Editor { dialog: None, group, threads, icon, color, tab, glyphs: None, emoji: 0, unnamed: false, name, monogram, custom, query, scroll, on, _heard: heard }
    }

    fn typed(&mut self, event: &InputEvent, window: &mut Window, cx: &mut Context<Self>, change: impl FnOnce(&mut Self, &mut Context<Self>)) {
        match event {
            InputEvent::PressEnter { .. } => self.submit(window, cx),
            InputEvent::Change => change(self, cx),
            _ => {}
        }
        cx.notify();
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let name = self.name.read(cx).value().trim().to_string();
        if name.is_empty() {
            self.unnamed = true;
            return cx.notify();
        }
        let group = ThreadGroup { name, icon: self.icon.clone(), color: self.color.clone(), ..self.group.clone() };
        let (dialog, on) = (self.dialog.clone(), self.on.clone());
        window.defer(cx, move |window, cx| {
            if let Some(dialog) = dialog {
                dialog.close(window, cx);
            }
            on(group, window, cx);
        });
    }

    /// Takes a symbol, or no icon at all; the monogram's letters go with either.
    fn set_icon(&mut self, icon: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        self.icon = icon;
        self.monogram.update(cx, |field, cx| field.set_value("", window, cx));
        cx.notify();
    }

    /// Takes a named color, or lets go of the one it has.
    fn set_color(&mut self, name: &'static str, window: &mut Window, cx: &mut Context<Self>) {
        self.color = if self.color.as_deref() == Some(name) { None } else { Some(name.into()) };
        self.custom.update(cx, |field, cx| field.set_value("", window, cx));
        cx.notify();
    }

    fn show(&mut self, tab: Tab, window: &mut Window, cx: &mut Context<Self>) {
        self.tab = tab;
        let placeholder = tr(if tab == Tab::Emoji { "Search emoji" } else { "Search icons" }, cx);
        self.query.update(cx, |field, cx| field.set_placeholder(placeholder, window, cx));
        self.restart(window, cx);
    }

    /// Shows another list from its top, which no query narrows.
    fn restart(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.query.update(cx, |field, cx| field.set_value("", window, cx));
        self.scroll.scroll_to_item(0, ScrollStrategy::Top);
        cx.notify();
    }

    fn header(&self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let (muted, danger) = (look(cx).text_muted, look(cx).danger);
        let tile = div().flex().flex_none().items_center().justify_center().size(px(40.)).rounded(radius::CONTROL).bg(look(cx).surface_muted);
        let ring = self.name.focus_handle(cx).is_focused(window).then(|| focus_ring(radius::SM, 0., 1., cx));
        let name = kit_input::Input::new(&self.name).appearance(false).bordered(false).focus_bordered(false).aria_label(tr("Group name", cx)).p_0();
        let name = text(name, 500, 16., 24.).h(px(24.));
        let refused = self.unnamed.then(|| text(div(), 400, 12., 18.).id("error").role(Role::Alert).text_color(danger).child(tr("Name the group.", cx)));
        let names = div()
            .flex_1()
            .min_w_0()
            .child(text(div(), 400, 12., 16.).text_color(muted).child(format!("Edit group · {}", threads(self.threads))))
            .child(div().relative().mt(px(4.)).child(name).children(ring))
            .children(refused);
        let mark = group_mark(self.icon.as_deref(), self.color.as_deref(), 18., cx);
        div().flex().items_center().gap(px(12.)).p(px(16.)).child(tile.child(mark)).child(names).child(self.color_menu(cx))
    }

    fn color_menu(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let named = self.color.clone().unwrap_or_else(|| "none".into());
        let shown: SharedString = match self.color.as_deref() {
            None => tr("No color", cx),
            Some(color) if is_custom_color(color) => color.to_uppercase().into(),
            Some(color) => capital(color).into(),
        };
        let look = look(cx);
        let (border, over, foreground) = (look.border, look.surface_muted, look.foreground);
        let swatch = self.color.as_deref().and_then(|color| group_color(color, cx));
        let dot = div().flex_none().size(px(12.)).rounded_full().border_1().border_color(swatch.unwrap_or(border)).when_some(swatch, |dot, color| dot.bg(color));
        let editor = cx.entity();
        Popover::new("color")
            .name(tr("Group color", cx))
            .align(Align::End)
            .trigger(move |trigger| {
                text(base::Button::new("color-trigger"), 400, 14., 20.)
                    .track_focus(&trigger.focus)
                    .accessibility_label(format!("Group color: {named}"))
                    .aria_expanded(trigger.open)
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(8.))
                    .px(px(10.))
                    .py(px(6.))
                    .rounded(radius::CONTROL)
                    .border_1()
                    .border_color(border)
                    .text_color(foreground)
                    .hover(move |trigger| trigger.bg(over))
                    .child(dot)
                    .child(shown)
                    .child(icon("chevron-down", 14.))
            })
            .content(move |_, window, cx| colors(&editor, window, cx))
    }

    /// The names of a list's categories; none is pressed while a query is asked of them all.
    fn categories(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let searches = !self.query.read(cx).value().trim().is_empty();
        let (label, names, chosen) = match self.tab {
            Tab::Emoji => ("Group emoji", emojis::Group::iter().map(emoji_category).collect::<Vec<_>>(), self.emoji),
            _ => ("Icon category", ["All"].into_iter().chain(GROUP_GLYPHS.iter().map(|(name, _)| *name)).collect(), self.glyphs.map_or(0, |at| at + 1)),
        };
        let look = look(cx);
        let (muted, foreground, back) = (look.text_muted, look.foreground, look.surface_muted);
        let names: Vec<AnyElement> = (names.into_iter().enumerate())
            .map(|(at, name)| {
                let on = !searches && at == chosen;
                let focus = window.use_keyed_state(name, cx, |_, cx| cx.focus_handle()).read(cx).clone();
                let ring = focus_visible(&focus, window).then(|| focus_ring(radius::CONTROL, 0., -2., cx));
                base::Button::new(name)
                    .track_focus(&focus)
                    .accessibility_label(tr(name, cx))
                    .aria_toggled(if on { Toggled::True } else { Toggled::False })
                    .relative()
                    .flex()
                    .justify_start()
                    .px(px(8.))
                    .py(px(6.))
                    .rounded(radius::CONTROL)
                    .text_color(if on { foreground } else { muted })
                    .when(on, |button| button.bg(back))
                    .hover(move |button| button.text_color(foreground))
                    .on_click(cx.listener(move |editor, _, window, cx| {
                        match editor.tab {
                            Tab::Emoji => editor.emoji = at,
                            _ => editor.glyphs = at.checked_sub(1),
                        }
                        editor.restart(window, cx);
                    }))
                    .child(tr(name, cx))
                    .children(ring)
                    .into_any_element()
            })
            .collect();
        div().id("categories").role(Role::Group).aria_label(tr(label, cx)).flex().flex_none().flex_col().gap(px(2.)).w(px(112.)).p(px(8.)).overflow_y_scroll().children(names)
    }

    fn symbols(&self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let query = self.query.read(cx).value();
        let (found, search, nothing) = match self.tab {
            Tab::Emoji => (emoji(self.emoji, &query), "Search emoji", "No emoji has that name."),
            _ => (glyphs(self.glyphs, &query), "Search icons", "No icon has that name."),
        };
        let wide = f32::from(window.viewport_size().width - px(32.)).min(WIDTH);
        let columns = (((wide - BESIDE) / CELL) as usize).max(1);
        let list = if found.is_empty() {
            div().p(px(16.)).text_center().text_color(look(cx).text_muted).child(tr(nothing, cx)).into_any_element()
        } else {
            let rows = found.len().div_ceil(columns);
            let draw = cx.processor(move |editor: &mut Editor, range: Range<usize>, window, cx| {
                let row = |row: usize| &found[row * columns..found.len().min((row + 1) * columns)];
                range.map(|at| div().flex().h(px(CELL)).children(row(at).iter().map(|symbol| editor.cell(*symbol, window, cx)).collect::<Vec<_>>())).collect::<Vec<_>>()
            });
            uniform_list("symbols", rows, draw).track_scroll(&self.scroll).flex_1().min_h_0().into_any_element()
        };
        let field = SearchField::new(&self.query, tr(search, cx));
        let grid = div().flex().flex_1().flex_col().gap(px(8.)).min_w_0().border_l_1().border_color(look(cx).border_subtle).p(px(8.)).child(field).child(list);
        div().flex().size_full().child(self.categories(window, cx)).child(grid)
    }

    fn cell(&self, symbol: Symbol, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let (label, stored) = (symbol.label(), symbol.stored());
        let on = self.icon.as_ref() == Some(&stored);
        let focus = window.use_keyed_state(label.clone(), cx, |_, cx| cx.focus_handle()).read(cx).clone();
        let ring = focus_visible(&focus, window).then(|| focus_ring(radius::CONTROL, 0., -2., cx));
        let look = look(cx);
        let (muted, foreground, back) = (look.text_muted, look.foreground, look.surface_muted);
        text(base::Button::new(label.clone()), 400, 18., 20.)
            .track_focus(&focus)
            .accessibility_label(label)
            .aria_toggled(if on { Toggled::True } else { Toggled::False })
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(px(CELL))
            .rounded(radius::CONTROL)
            .text_color(if on { foreground } else { muted })
            .when(on, |cell| cell.bg(back))
            .hover(move |cell| cell.bg(back).text_color(foreground))
            .on_click(cx.listener(move |editor, _, window, cx| editor.set_icon(Some(stored.clone()), window, cx)))
            .child(match symbol {
                Symbol::Glyph(name) => icon(name, 18.).into_any_element(),
                Symbol::Emoji(emoji) => emoji.as_str().into_any_element(),
            })
            .children(ring)
            .into_any_element()
    }
}

fn capital(name: &str) -> String {
    let mut letters = name.chars();
    letters.next().map(|first| first.to_uppercase().chain(letters).collect()).unwrap_or_default()
}

/// What the color's popover shows: the named colors, and a field for any other.
fn colors(editor: &Entity<Editor>, window: &mut Window, cx: &mut App) -> Div {
    let (chosen, custom) = (editor.read(cx).color.clone(), editor.read(cx).custom.clone());
    let swatches = identity::COLORS.map(|name| swatch(editor, name, chosen.as_deref() == Some(name), window, cx).into_any_element());
    let mut swatches = swatches.into_iter();
    let rows = (0..2).map(|_| div().flex().gap(px(8.)).children(swatches.by_ref().take(9).collect::<Vec<_>>())).collect::<Vec<_>>();
    let named = div().id("colors").role(Role::RadioGroup).aria_label(tr("Group color", cx)).flex().flex_col().gap(px(8.)).children(rows);
    let own = div().flex().items_center().justify_between().gap(px(8.)).text_color(look(cx).text_muted).child(tr("Custom color", cx));
    div().flex().flex_col().gap(px(12.)).child(named).child(own.child(field(&custom, "Custom color", window, cx).w(px(96.))))
}

fn swatch(editor: &Entity<Editor>, name: &'static str, on: bool, window: &mut Window, cx: &mut App) -> impl IntoElement + use<> {
    let focus = window.use_keyed_state(name, cx, |_, cx| cx.focus_handle()).read(cx).clone();
    let look = look(cx);
    let around = |color: Hsla, spread: f32| BoxShadow { color, offset: Default::default(), blur_radius: px(0.), spread_radius: px(spread), inset: false };
    let rings = if on { vec![around(look.foreground, 3.), around(look.surface_raised, 2.)] } else { Vec::new() };
    let ring = focus_visible(&focus, window).then(|| focus_ring(px(10.), 0., 3., cx));
    let editor = editor.clone();
    div()
        .id(name)
        .data("color", name)
        .role(Role::RadioButton)
        .aria_label(name)
        .aria_toggled(if on { Toggled::True } else { Toggled::False })
        .track_focus(&focus.tab_stop(true))
        .relative()
        .flex_none()
        .size(px(20.))
        .rounded_full()
        .bg(group_color(name, cx).unwrap_or_default())
        .shadow(rings)
        .on_click(move |_, window, cx| editor.update(cx, |editor, cx| editor.set_color(name, window, cx)))
        .children(ring)
}

impl Render for Editor {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(dialog) = self.dialog.clone() else { return div() };
        let editor = cx.weak_entity();
        let labels = TABS.map(|(_, label)| tr(label, cx));
        let chosen = TABS.iter().position(|(tab, _)| *tab == self.tab).unwrap_or(0);
        let tabs = SegmentedControl::new("tab", tr("Icon type", cx), labels, chosen).on_choose(move |at, window, cx| {
            let _ = editor.update(cx, |editor, cx| editor.show(TABS[at].0, window, cx));
        });
        let picker = match self.tab {
            Tab::Monogram => div().p(px(16.)).child(field(&self.monogram, "Group monogram", window, cx)),
            _ => self.symbols(window, cx),
        };
        let without = Button::new("remove").variant(Variant::Ghost).label(tr("Remove icon", cx)).disabled(self.icon.is_none());
        let buttons = div()
            .flex()
            .items_center()
            .gap(px(8.))
            .p(px(12.))
            .child(without.on_click(cx.listener(|editor, _, window, cx| editor.set_icon(None, window, cx))))
            .child(div().flex_1())
            .child(Button::new("cancel").variant(Variant::Ghost).label(tr("Cancel", cx)).on_click(move |_, window, cx| dialog.close(window, cx)))
            .child(Button::new("save").label(tr("Save", cx)).on_click(cx.listener(|editor, _, window, cx| editor.submit(window, cx))));
        div()
            .child(self.header(window, cx))
            .child(div().flex().px(px(16.)).pb(px(12.)).child(tabs))
            .child(div().h(px(320.)).border_y_1().border_color(look(cx).border_subtle).child(picker))
            .child(buttons)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn known(name: &str) -> Known {
        let group = ThreadGroup { id: name.into(), name: name.into(), icon: None, color: None, collapsed: false, extra: Map::new() };
        Known { group, threads: 0, first: None }
    }

    #[test]
    fn a_group_is_offered_only_under_a_name_that_is_free() {
        let known = [known("Release")];
        assert_eq!([" Docs ", "release", "RELEASE ", "Rel", " "].map(|query| new_name(query, &known)), [Some("Docs"), None, None, Some("Rel"), None]);
    }

    #[test]
    fn the_editor_opens_where_the_icon_came_from() {
        let tabs = [None, Some("iconly:rocket"), Some("🚀"), Some("AB"), Some("ż1")].map(tab_of);
        assert_eq!(tabs, [Tab::Icons, Tab::Icons, Tab::Emoji, Tab::Monogram, Tab::Monogram]);
        assert_eq!(["", "A", "ż1", "ABC", "A-", "🚀"].map(is_monogram), [true, true, true, false, false, false]);
    }

    #[test]
    fn a_query_is_asked_of_every_category() {
        let names = |symbols: Vec<Symbol>| symbols.into_iter().map(Symbol::stored).collect::<Vec<_>>();
        assert_eq!(names(glyphs(Some(0), " Pull request")), ["iconly:git-pull-request"]);
        assert_eq!(names(glyphs(Some(0), "")).len(), GROUP_GLYPHS[0].1.len());
        assert_eq!(names(glyphs(None, "")).len(), GROUP_GLYPHS.iter().map(|(_, names)| names.len()).sum::<usize>());
        assert!(names(emoji(0, "rocket")).contains(&"🚀".to_string()));
        assert!(!names(emoji(0, "")).contains(&"🚀".to_string()));
        assert!((0..9).all(|category| !emoji(category, "").is_empty()));
    }
}
