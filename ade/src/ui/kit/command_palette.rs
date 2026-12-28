//! `@rokartur/ui/command-palette` with the results the app's own palette draws under it (`palette-results.tsx`): a field
//! over the rows that answer it, which the arrows walk and Enter runs.
//!
//! ```ignore
//! let palette = cx.new(|cx| CommandPalette::new(Rows::Actions, "Run a command...", window, cx));
//! palette.update(cx, |palette, cx| palette.set_items(items, cx));
//! cx.subscribe_in(&palette, window, |this, _, event: &Event, window, cx| …);
//! Dialog::new(move |_, _, _| palette.clone()).initial_focus(Initial::This(focus)).w(px(576.)).max_w(relative(0.9))
//! ```
//!
//! What a row opens is another palette in its place, one with [`CommandPalette::nested`].

use std::collections::HashMap;
use std::ops::Range;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui_kit::base::motion::spring;
use gpui_kit::base::{self, ScrollbarAxis};
use gpui_kit::component::input as kit;
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Context, Div, ElementId, Entity, EventEmitter, FocusHandle, Focusable, HighlightStyle, InspectedPart, Role, ScrollHandle, SharedString, Stateful, StyleRefinement, StyledText,
    Subscription, Window, canvas, div, point, px, rgb, transparent_black,
};

use super::input::InputState;
use super::motion::{self, along, entering, sprung};
use super::scroll_area::{Kind, Scrollbars};
use super::{focus_ring, focus_visible};
use crate::i18n::tr;
use crate::look::{duration, floating, look, radius, text};
use crate::ui::icons::icon;

/// A row of a palette.
#[derive(Clone)]
pub struct Item {
    id: SharedString,
    label: SharedString,
    description: Option<SharedString>,
    group: Option<SharedString>,
    keywords: Vec<SharedString>,
    icon: &'static str,
    shortcut: Option<SharedString>,
    pinned: bool,
    reason: Option<SharedString>,
    opens: bool,
}

impl Item {
    pub fn new(id: impl Into<SharedString>, label: impl Into<SharedString>) -> Item {
        Item { id: id.into(), label: label.into(), description: None, group: None, keywords: Vec::new(), icon: "command", shortcut: None, pinned: false, reason: None, opens: false }
    }

    pub fn description(mut self, description: Option<impl Into<SharedString>>) -> Item {
        self.description = description.map(Into::into).filter(|line| !line.is_empty());
        self
    }

    /// The heading it stands under, "Actions" by default.
    pub fn group(mut self, group: impl Into<SharedString>) -> Item {
        self.group = Some(group.into());
        self
    }

    /// It is found by these too.
    pub fn keywords(mut self, words: impl IntoIterator<Item = impl Into<SharedString>>) -> Item {
        self.keywords.extend(words.into_iter().map(Into::into));
        self
    }

    pub fn shortcut(mut self, keys: Option<impl Into<SharedString>>) -> Item {
        self.shortcut = keys.map(Into::into);
        self
    }

    /// Stays whatever the query is: it says that rows are loading, or that they could not be.
    pub fn pinned(mut self) -> Item {
        self.pinned = true;
        self
    }

    /// Why it cannot be run now, shown in place of its description.
    pub fn reason(mut self, reason: Option<impl Into<SharedString>>) -> Item {
        self.reason = reason.map(Into::into);
        self
    }

    /// Running it opens a list of its own.
    pub fn opens(mut self) -> Item {
        self.opens = true;
        self
    }

    fn answers(&self, query: &str) -> bool {
        let words = [Some(&self.label), self.description.as_ref(), self.group.as_ref()].into_iter().flatten().chain(&self.keywords);
        self.pinned || words.map(SharedString::as_ref).collect::<Vec<_>>().join(" ").to_lowercase().contains(query)
    }
}

/// How the rows are laid out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rows {
    /// In groups; the frame follows their height.
    Plain,
    /// In groups, with what the keys do under them.
    Actions,
    /// Lines of files: the label, then the description with the query marked in it.
    Lines,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    /// What is typed changed.
    Query(SharedString),
    /// The row with this id was run.
    Choose(SharedString),
    /// A nested palette was left for the one it opened from.
    Back,
    Close,
}

type Under = Rc<dyn Fn(&mut Window, &mut App) -> AnyElement>;

pub struct CommandPalette {
    rows: Rows,
    input: Entity<InputState>,
    items: Vec<Item>,
    /// The items that answer the query.
    found: Vec<usize>,
    row: Option<usize>,
    nested: bool,
    ringed: bool,
    warning: Option<SharedString>,
    under: Option<Under>,
    scroll: ScrollHandle,
    drawn: Option<Drawn>,
    clear: FocusHandle,
    close: FocusHandle,
    back: FocusHandle,
    _heard: [Subscription; 2],
}

impl EventEmitter<Event> for CommandPalette {}

impl Focusable for CommandPalette {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.input.focus_handle(cx)
    }
}

const ROW: f32 = 34.;
const HEADING: f32 = 25.;
const GAP: f32 = 6.;
/// How much lower a line of 12 px starts to stand on the baseline of one of 14 px: the engine aligns their boxes.
const BASELINE: f32 = 2.5;
/// Rows that move no further than this glide to their new places; a longer way is a jump.
const GLIDE: usize = 6;
/// `spring.smooth`, and when nothing of it is left to see.
const SMOOTH: Duration = Duration::from_millis(200);
const STILL: Duration = Duration::from_millis(600);
/// How high the list is when it says that nothing answers.
const EMPTY: f32 = 69.;

/// Where a row or a heading stands in the list and how it got there.
#[derive(Clone, Copy)]
struct Place {
    top: f32,
    /// How far from its place it was, and when.
    from: Option<(f32, Instant)>,
    came: Option<Instant>,
}

impl Place {
    fn off(&self, now: Instant) -> f32 {
        self.from.map_or(0., |(off, since)| off * (1. - sprung(now.saturating_duration_since(since), SMOOTH)))
    }

    fn shown(&self, now: Instant) -> f32 {
        self.came.map_or(1., |came| along(now.saturating_duration_since(came), duration::STANDARD, motion::ENTER))
    }

    fn moves(&self, now: Instant) -> bool {
        self.from.map(|(_, since)| since).into_iter().chain(self.came).any(|since| now.saturating_duration_since(since) < STILL)
    }

    /// `was` in the new place, `by` lower on the screen than its old one: it glides there from where it is seen now.
    fn follows(was: &Place, top: f32, by: f32, glides: bool, now: Instant) -> Place {
        let from = if by.abs() < 0.01 { was.from } else { glides.then(|| (was.off(now) - by, now)) };
        Place { top, from, came: was.came }
    }
}

/// A row that left the list, or a heading, on its way out.
struct Gone {
    item: Option<Item>,
    group: SharedString,
    top: f32,
    /// How far below its group's top it was.
    below: f32,
    /// It had the highlight.
    lit: bool,
    since: Instant,
}

/// What the list shows. In a plain one the rows leave before the line about nothing found comes, and the other way round.
#[derive(Clone, Copy)]
enum Stage {
    Rows { from: f32, since: Instant },
    RowsLeave(Instant),
    Empty(Option<Instant>),
    EmptyLeaves(Instant),
}

/// The list as it was last drawn.
struct Drawn {
    stage: Stage,
    items: Vec<Item>,
    rows: HashMap<SharedString, Place>,
    groups: HashMap<SharedString, Place>,
    gone: Vec<Gone>,
    lit: Option<usize>,
    /// How high its content is.
    high: f32,
}

impl CommandPalette {
    pub fn new(rows: Rows, placeholder: impl Into<SharedString>, window: &mut Window, cx: &mut Context<CommandPalette>) -> CommandPalette {
        let input = cx.new(|cx| InputState::new(window, cx).placeholder(placeholder));
        let typed = cx.subscribe_in(&input, window, |this, input, event: &kit::InputEvent, _, cx| {
            if let kit::InputEvent::Change = event {
                let query = input.read(cx).value();
                this.row = None;
                this.find(cx);
                cx.emit(Event::Query(query));
            }
        });
        let this = cx.weak_entity();
        let keys = cx.intercept_keystrokes(move |event, window, cx| {
            let taken = this.update(cx, |this, cx| {
                let stroke = &event.keystroke;
                // One that closed still hears the keys until it is dropped, and what has the keyboard then is not its own.
                let within = [&this.input.focus_handle(cx), &this.clear, &this.close, &this.back].iter().any(|own| own.is_focused(window));
                if within && stroke.key == "k" && (stroke.modifiers.platform || stroke.modifiers.control) {
                    this.input.focus_handle(cx).focus(window, cx);
                    return true;
                }
                let input = this.input.read(cx);
                input.focus_handle(cx).is_focused(window) && !input.is_composing() && !stroke.modifiers.modified() && this.key(&stroke.key, window, cx)
            });
            if matches!(taken, Ok(true)) {
                cx.stop_propagation();
            }
        });
        CommandPalette {
            rows,
            input,
            items: Vec::new(),
            found: Vec::new(),
            row: None,
            nested: false,
            ringed: false,
            warning: None,
            under: None,
            scroll: ScrollHandle::new(),
            drawn: None,
            clear: cx.focus_handle(),
            close: cx.focus_handle(),
            back: cx.focus_handle(),
            _heard: [typed, keys],
        }
    }

    /// Opened from a row of another, which Backspace in the empty field and its button go back to.
    pub fn nested(mut self) -> CommandPalette {
        self.nested = true;
        self
    }

    /// What stands between the field and the rows, such as the chips that narrow them.
    pub fn under(mut self, build: impl Fn(&mut Window, &mut App) -> AnyElement + 'static) -> CommandPalette {
        self.under = Some(Rc::new(build));
        self
    }

    pub fn set_items(&mut self, items: Vec<Item>, cx: &mut Context<CommandPalette>) {
        self.items = items;
        self.find(cx);
    }

    /// A line under the rows about what went wrong.
    pub fn set_warning(&mut self, warning: Option<SharedString>, cx: &mut Context<CommandPalette>) {
        self.warning = warning;
        cx.notify();
    }

    /// Highlights the first row and has the keyboard again, after a press on something under the field.
    pub fn restart(&mut self, window: &mut Window, cx: &mut Context<CommandPalette>) {
        self.row = Some(0);
        self.input.focus_handle(cx).focus(window, cx);
        cx.notify();
    }

    pub fn query(&self, cx: &App) -> SharedString {
        self.input.read(cx).value()
    }

    fn find(&mut self, cx: &mut Context<CommandPalette>) {
        let query = self.query(cx).trim().to_lowercase();
        let mut found: Vec<usize> = (0..self.items.len()).filter(|item| query.is_empty() || self.items[*item].answers(&query)).collect();
        if self.rows != Rows::Lines {
            // The rows of a group stand together, where its first one is.
            let mut groups: Vec<Option<&SharedString>> = Vec::new();
            for item in &found {
                if !groups.contains(&self.items[*item].group.as_ref()) {
                    groups.push(self.items[*item].group.as_ref());
                }
            }
            let place: Vec<usize> = self.items.iter().map(|item| groups.iter().position(|group| *group == item.group.as_ref()).unwrap_or(groups.len())).collect();
            found.sort_by_key(|item| place[*item]);
        }
        self.found = found;
        cx.notify();
    }

    fn walk(&mut self, to: usize, cx: &mut Context<CommandPalette>) {
        self.row = Some(to.min(self.found.len().saturating_sub(1)));
        self.reveal();
        cx.notify();
    }

    /// Scrolls the highlighted row into the list, and no further.
    fn reveal(&self) {
        let Some(row) = self.row.filter(|row| *row < self.found.len()) else { return };
        let (top, _) = self.places();
        let (offset, high) = (self.scroll.offset(), f32::from(self.scroll.bounds().size.height));
        let (from, to) = (top[row], top[row] + ROW);
        let mut y = -f32::from(offset.y);
        if to > y + high {
            y = to - high;
        }
        if from < y {
            y = from;
        }
        self.scroll.set_offset(point(offset.x, px(-y)));
    }

    /// Where each row starts in the list, and how high the list is.
    fn places(&self) -> (Vec<f32>, f32) {
        let mut at = GAP;
        let mut group = None;
        let mut top = Vec::with_capacity(self.found.len());
        for item in &self.found {
            let next = Some(&self.items[*item].group);
            if self.rows != Rows::Lines && group != next {
                at += HEADING + if group.is_some() { GAP } else { 0. };
                group = next;
            }
            top.push(at);
            at += ROW;
        }
        (top, at + GAP)
    }

    /// What a key in the field does; whether it did anything.
    fn key(&mut self, key: &str, window: &mut Window, cx: &mut Context<CommandPalette>) -> bool {
        let empty = self.query(cx).is_empty();
        match key {
            "down" => self.walk(self.row.map_or(0, |row| row + 1), cx),
            "up" => self.walk(self.row.unwrap_or(self.found.len()).saturating_sub(1), cx),
            "home" => self.walk(0, cx),
            "end" => self.walk(self.found.len(), cx),
            "enter" => {
                // After typing, with nothing highlighted yet, it is the best match.
                let row = self.row.or((!empty).then_some(0));
                if let Some(row) = row.filter(|row| *row < self.found.len()) {
                    self.choose(row, window, cx);
                }
            }
            "backspace" if empty && self.nested => cx.emit(Event::Back),
            "escape" if empty => cx.emit(Event::Close),
            "escape" => self.empty(window, cx),
            _ => return false,
        }
        true
    }

    fn empty(&mut self, window: &mut Window, cx: &mut Context<CommandPalette>) {
        if !self.query(cx).is_empty() {
            self.input.update(cx, |input, cx| input.set_value("", window, cx));
            cx.emit(Event::Query(SharedString::default()));
        }
        self.row = None;
        self.input.focus_handle(cx).focus(window, cx);
        self.find(cx);
    }

    /// Runs the row at `index` of those shown, as a key of the window for it does.
    pub fn pick(&mut self, index: usize, window: &mut Window, cx: &mut Context<CommandPalette>) {
        if index < self.found.len() {
            self.choose(index, window, cx);
        }
    }

    fn choose(&mut self, row: usize, window: &mut Window, cx: &mut Context<CommandPalette>) {
        let item = &self.items[self.found[row]];
        if item.reason.is_none() {
            let id = item.id.clone();
            self.empty(window, cx);
            cx.emit(Event::Choose(id));
        }
    }

    /// How much of the list shows at most.
    fn most(&self, window: &Window) -> f32 {
        if self.rows == Rows::Plain { 342. } else { 342f32.min(f32::from(window.viewport_size().height) * 0.54) }
    }

    fn group(&self, item: &Item, cx: &App) -> SharedString {
        item.group.clone().unwrap_or_else(|| tr("Actions", cx))
    }

    /// Takes in what is found now: who comes, who goes and who glides to another place.
    fn lay(&mut self, window: &mut Window, cx: &mut Context<CommandPalette>) {
        let now = cx.background_executor().now();
        let (plain, still) = (self.rows == Rows::Plain, look(cx).reduced_motion);
        let over = |since: Instant| still || now.saturating_duration_since(since) >= duration::INSTANT;
        let (tops, high) = self.places();
        let empty = self.found.is_empty();
        let first = self.drawn.is_none();
        let most = self.most(window);
        let scrolled = f32::from(self.scroll.offset().y);
        let items: Vec<Item> = self.found.iter().map(|item| self.items[*item].clone()).collect();
        let named: Vec<SharedString> = items.iter().map(|item| self.group(item, cx)).collect();
        let drawn = self.drawn.get_or_insert_with(|| Drawn {
            stage: if empty { Stage::Empty((!plain).then_some(now)) } else { Stage::Rows { from: 1., since: now } },
            items: Vec::new(),
            rows: HashMap::new(),
            groups: HashMap::new(),
            gone: Vec::new(),
            lit: None,
            high: 0.,
        });
        drawn.gone.retain(|gone| !over(gone.since));
        let before = drawn.stage;
        drawn.stage = match drawn.stage {
            Stage::Rows { .. } if empty && plain && !still => Stage::RowsLeave(now),
            Stage::Rows { .. } if empty => Stage::Empty(Some(now)),
            Stage::RowsLeave(since) if !empty => Stage::Rows { from: 1. - along(now.saturating_duration_since(since), duration::INSTANT, motion::STANDARD), since: now },
            Stage::RowsLeave(since) if over(since) => Stage::Empty(Some(now)),
            Stage::Empty(_) if !empty && plain && !still => Stage::EmptyLeaves(now),
            Stage::Empty(_) if !empty => Stage::Rows { from: 1., since: now },
            Stage::EmptyLeaves(_) if empty => Stage::Empty(None),
            Stage::EmptyLeaves(since) if over(since) => Stage::Rows { from: 0., since: now },
            stage => stage,
        };
        let leaves = |drawn: &mut Drawn, stays: &dyn Fn(&SharedString) -> bool, group_stays: &dyn Fn(&SharedString) -> bool| {
            let lit = drawn.lit;
            let mut headed = None;
            for (index, item) in drawn.items.iter().enumerate() {
                let Some(place) = drawn.rows.get(&item.id) else { continue };
                let group = item.group.clone().unwrap_or_else(|| tr("Actions", cx));
                if headed.as_ref() != Some(&group) {
                    if let Some(place) = drawn.groups.get(&group).filter(|_| !group_stays(&group)) {
                        drawn.gone.push(Gone { item: None, group: group.clone(), top: place.top, below: 0., lit: false, since: now });
                    }
                    headed = Some(group.clone());
                }
                if !stays(&item.id) {
                    let below = drawn.groups.get(&group).map_or(0., |heading| place.top - heading.top);
                    drawn.gone.push(Gone { item: Some(item.clone()), group, top: place.top, below, lit: lit == Some(index), since: now });
                }
            }
        };
        match drawn.stage {
            Stage::RowsLeave(_) => {
                if matches!(before, Stage::Rows { .. }) {
                    drawn.gone.clear();
                    leaves(drawn, &|_| false, &|_| false);
                }
            }
            Stage::Empty(_) | Stage::EmptyLeaves(_) => {
                drawn.items.clear();
                drawn.rows.clear();
                drawn.groups.clear();
                drawn.gone.clear();
                drawn.high = EMPTY;
            }
            Stage::Rows { .. } => {
                if matches!(before, Stage::RowsLeave(_)) {
                    drawn.gone.clear();
                }
                let same = drawn.items.len() == items.len() && drawn.items.iter().zip(&items).all(|(was, is)| was.id == is.id);
                if !same {
                    // The page's rows glide on the screen, and the panel around them is in its middle.
                    let lead = |high: f32, scrolled: f32| if plain { 0. } else { scrolled.max(most.min(high) - high) - most.min(high) / 2. };
                    let by = lead(high, scrolled) - lead(drawn.high, scrolled);
                    let was: HashMap<&SharedString, usize> = drawn.items.iter().enumerate().map(|(index, item)| (&item.id, index)).collect();
                    let glides = !still && items.iter().enumerate().all(|(index, item)| was.get(&item.id).is_none_or(|was| was.abs_diff(index) <= GLIDE));
                    // All of a list that comes back comes as one.
                    let fresh = plain && drawn.items.is_empty();
                    let mut groups = HashMap::new();
                    let mut rows = HashMap::new();
                    for ((item, group), top) in items.iter().zip(&named).zip(&tops) {
                        if plain && !groups.contains_key(group) {
                            let top = top - HEADING;
                            let place = match drawn.groups.get(group) {
                                Some(was) => Place::follows(was, top, top - was.top, glides, now),
                                None => Place { top, from: None, came: (!fresh && !still).then_some(now) },
                            };
                            groups.insert(group.clone(), place);
                        }
                        let place = match drawn.rows.get(&item.id) {
                            Some(was) => Place::follows(was, *top, top + by - was.top, glides, now),
                            None => Place { top: *top, from: None, came: (!fresh && !still).then_some(now) },
                        };
                        rows.insert(item.id.clone(), place);
                    }
                    if plain && glides && !first {
                        leaves(drawn, &|id| rows.contains_key(id), &|group| groups.contains_key(group));
                    }
                    (drawn.rows, drawn.groups) = (rows, groups);
                }
                (drawn.items, drawn.high, drawn.lit) = (items, high, self.row);
            }
        }
        let moves = match drawn.stage {
            Stage::Rows { since, .. } => now.saturating_duration_since(since) < duration::STANDARD,
            Stage::Empty(since) => since.is_some_and(|since| now.saturating_duration_since(since) < duration::STANDARD),
            Stage::RowsLeave(_) | Stage::EmptyLeaves(_) => true,
        };
        if !still && (moves || !drawn.gone.is_empty() || drawn.rows.values().chain(drawn.groups.values()).any(|place| place.moves(now))) {
            window.request_animation_frame();
        }
    }

    fn header(&self, window: &mut Window, cx: &mut Context<CommandPalette>) -> AnyElement {
        let filled = !self.query(cx).is_empty();
        let focused = self.input.focus_handle(cx).is_focused(window) || self.clear.is_focused(window) || self.close.is_focused(window);
        // The button to clear grows out of a blur, and shrinks into one.
        let swap = motion::swapped("clear-shown", &(if filled { "x" } else { "" }).into(), STILL, window, cx).map(|(_, since)| since);
        let (seen, grown) = swap.filter(|_| filled).map_or((1., 1.), |since| (along(since, duration::INSTANT, motion::EASE_OUT), sprung(since, Duration::from_millis(160))));
        let gone = swap.filter(|since| !filled && *since < duration::INSTANT).map(|since| along(since, duration::INSTANT, motion::STANDARD));
        let ring = |focus: &FocusHandle, border: f32, window: &Window, cx: &App| focus_visible(focus, window).then(|| focus_ring(px(7.), border, 1., cx));
        let (clear_ring, close_ring) = (ring(&self.clear, 0., window, cx), ring(&self.close, 1., window, cx));
        let field_ring = (self.ringed && self.input.focus_handle(cx).is_focused(window)).then(|| focus_ring(radius::MD, 0., 1., cx));
        let mut inside = kit::Input::new(&self.input).appearance(false).bordered(false).focus_bordered(false).role(Role::EditableComboBox).aria_label(tr("Command palette", cx));
        inside.style().refine(&text(StyleRefinement::default(), 400, 14., 20.).h_auto().p_0());
        let look = look(cx);
        let (surface, foreground, muted) = (look.surface, look.foreground, look.text_muted);
        let button = |id: &'static str, focus: &FocusHandle| {
            base::Button::new(id)
                .track_focus(focus)
                .relative()
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .h(px(24.))
                .rounded(px(7.))
                .text_color(muted)
                .cursor_pointer()
                .transition_colors(duration::FAST)
                .hover(move |style| style.bg(surface).text_color(foreground))
        };
        div()
            .relative()
            .flex()
            .min_h(px(54.))
            .items_center()
            .gap(px(10.))
            .border_b_1()
            .border_color(look.border_subtle)
            .px(px(14.))
            .py(px(8.))
            .when(focused, |header| header.bg(look.surface_muted))
            .transition_colors(duration::FAST)
            .child(div().flex().flex_none().size(px(22.)).items_center().justify_center().text_color(muted).child(icon("search", 18.)))
            .child(div().relative().flex_1().min_w_0().text_color(foreground).child(inside).children(field_ring).children(gone.map(|gone| {
                let place = div().absolute().right_0().top(px(-2.)).flex().size(px(24.)).items_center().justify_center().text_color(muted);
                place.scale(1. - 0.4 * gone).fade_blurred(1. - gone, px(motion::SUBTLE * gone)).child(icon("x", 15.))
            })))
            .children(filled.then(|| {
                button("clear", &self.clear)
                    .w(px(24.))
                    .scale(0.6 + 0.4 * grown)
                    .fade_blurred(seen, px(motion::SUBTLE * (1. - grown)))
                    .accessibility_label(tr("Clear search", cx))
                    .on_click(cx.listener(|this, _, window, cx| this.empty(window, cx)))
                    .child(icon("x", 15.))
                    .children(clear_ring)
            }))
            .child(
                text(button("close", &self.close), 500, 12., 12.)
                    .min_w(px(27.))
                    .border_1()
                    .border_color(look.border_subtle)
                    .px(px(6.))
                    .accessibility_label(tr("Close command palette", cx))
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(Event::Close)))
                    .child("Esc")
                    .children(close_ring),
            )
            .child(
                text(div(), 500, 12., 12.)
                    .flex()
                    .flex_none()
                    .h(px(24.))
                    .min_w(px(38.))
                    .items_center()
                    .justify_center()
                    .rounded(px(7.))
                    .border_1()
                    .border_color(look.border)
                    .bg(look.surface_muted)
                    .px(px(6.))
                    // The web's line is half a pixel higher for the ⌘ from another font.
                    .pb(px(1.))
                    .text_color(muted)
                    .child(if cfg!(target_os = "macos") { "⌘ K" } else { "Ctrl K" }),
            )
            .into_any_element()
    }

    /// A row in its place, or as it leaves, without one, and with what is left of its highlight.
    #[allow(clippy::too_many_arguments)]
    fn row(&self, index: Option<usize>, item: &Item, query: &str, off: f32, shown: f32, lit_still: f32, cx: &Context<CommandPalette>) -> AnyElement {
        let look = look(cx);
        let (muted, lit) = (look.text_muted, look.surface_muted);
        let disabled = item.reason.is_some();
        let selected = index.is_some() && self.row == index;
        let description = item.reason.as_ref().or(item.description.as_ref());
        let shortcut = if item.opens { Some("›".into()) } else { item.shortcut.clone() };
        let row = div()
            .id(ElementId::Name(item.id.clone()))
            .when(index.is_some(), |row| row.role(Role::ListBoxOption).aria_label(item.label.clone()).aria_selected(selected))
            .when_some(item.reason.clone(), |row, reason| row.data("title", &reason).aria_description(reason))
            .relative()
            .translate(px(0.), px(off))
            .flex()
            .flex_none()
            .min_h(px(ROW))
            .items_center()
            .gap(px(10.))
            .rounded(px(8.))
            .px(px(8.))
            // The web's own fade hides that a row with a reason was meant to be paler.
            .fade(shown)
            .transition_colors(duration::INSTANT)
            .when(selected, |row| row.bg(lit))
            .when(lit_still > 0., |row| row.bg(lit.opacity(lit_still)))
            .when(disabled, |row| row.aria_disabled(true).cursor_not_allowed())
            .when_some(index.filter(|_| !disabled), |row, index| {
                row.cursor_pointer()
                    .on_mouse_move(cx.listener(move |this, _, _, cx| {
                        if this.row != Some(index) {
                            this.row = Some(index);
                            cx.notify();
                        }
                    }))
                    .on_click(cx.listener(move |this, _, window, cx| this.choose(index, window, cx)))
            });
        if self.rows == Rows::Lines {
            // Blanks run together, as in a page: the indentation of a line of code does not move it.
            let line = item.description.iter().flat_map(|line| line.split_whitespace()).collect::<Vec<_>>().join(" ");
            let found = marked(&line, query);
            let said = found.clone().map(|range| line[range].to_string());
            let marks = found.map(|range| (range, HighlightStyle { color: Some(rgb(0x000000).into()), background_color: Some(rgb(0xffff00).into()), ..HighlightStyle::default() }));
            return row
                .child(text(div(), 400, 14., 20.).min_w_0().truncate().child(item.label.clone()))
                .child(text(div(), 400, 14., 20.).min_w_0().flex_1().truncate().text_color(look.text_secondary).relative().child(StyledText::new(line).with_highlights(marks)).children(said.map(told)))
                .into_any_element();
        }
        row.child(div().flex().flex_none().size(px(16.)).items_center().justify_center().text_color(muted).child(icon(item.icon, 16.)))
            .child(
                div()
                    .flex()
                    .min_w_0()
                    .flex_1()
                    .gap(px(8.))
                    .child(text(div(), 500, 14., 20.).flex_none().max_w_full().truncate().child(item.label.clone()))
                    .children(description.map(|line| text(div(), 400, 12., 16.).min_w_0().pt(px(BASELINE)).truncate().text_color(muted).child(line.clone()))),
            )
            .children(shortcut.map(|keys| {
                text(div(), 500, 11., 11.)
                    .flex()
                    .flex_none()
                    .h(px(18.))
                    .min_w(px(18.))
                    .items_center()
                    .justify_center()
                    .rounded(px(5.))
                    .border_1()
                    .border_color(transparent_black())
                    .bg(look.surface_muted)
                    .px(px(4.))
                    .text_color(muted)
                    .child(keys)
            }))
            .into_any_element()
    }

    /// The rows in their groups, each on its way to its place.
    fn list(&mut self, window: &mut Window, cx: &mut Context<CommandPalette>) -> Vec<AnyElement> {
        self.lay(window, cx);
        let now = cx.background_executor().now();
        let muted = look(cx).text_muted;
        let Some(drawn) = &self.drawn else { return Vec::new() };
        let past = |since: Instant| now.saturating_duration_since(since);
        let whole = match drawn.stage {
            Stage::Empty(_) | Stage::EmptyLeaves(_) => {
                let (seen, off, blur) = match drawn.stage {
                    Stage::EmptyLeaves(since) => {
                        let gone = along(past(since), duration::INSTANT, motion::STANDARD);
                        (1. - gone, -4. * gone, 0.)
                    }
                    Stage::Empty(Some(since)) if !look(cx).reduced_motion => {
                        let come = along(past(since), duration::STANDARD, motion::ENTER);
                        (come, GAP * (1. - come), motion::SUBTLE * (1. - come))
                    }
                    _ => (1., 0., 0.),
                };
                let empty = div()
                    .translate(px(0.), px(off))
                    .fade_blurred(seen, px(blur))
                    .child(div().flex().size(px(32.)).mb(px(5.)).items_center().justify_center().text_color(muted).child(icon("search", 20.)))
                    .child(
                        div()
                            .flex()
                            .child(text(div(), 500, 14., 20.).child(tr("No matching actions", cx)))
                            .child(text(div(), 400, 12., 16.).pt(px(BASELINE)).text_color(muted).child(tr("Try a different word or clear the search.", cx))),
                    );
                return vec![empty.into_any_element()];
            }
            Stage::Rows { from, since } => from + (1. - from) * along(past(since), duration::STANDARD, motion::ENTER),
            Stage::RowsLeave(_) => 0.,
        };
        let query = self.query(cx).trim().to_lowercase();
        let heading = |name: SharedString| text(div(), 500, 12., 16.).flex_none().px(px(8.)).pt(px(6.)).pb(px(3.)).text_color(muted).child(name);
        let mut rows = Vec::new();
        for gone in &drawn.gone {
            let left = 1. - along(past(gone.since), duration::INSTANT, motion::STANDARD);
            // It goes with its group, if that stays.
            let top = drawn.groups.get(&gone.group).map_or(gone.top, |group| group.top + group.off(now) + gone.below);
            let place = div().absolute().left(px(8.)).right(px(8.)).top(px(top)).fade(left);
            rows.push(match &gone.item {
                None => place.child(heading(gone.group.clone())).into_any_element(),
                Some(item) => place.child(self.row(None, item, &query, 0., 1., if gone.lit { left } else { 0. }, cx)).into_any_element(),
            });
        }
        if let Stage::RowsLeave(_) = drawn.stage {
            // The list keeps its height until they are gone.
            rows.push(div().flex_none().h(px(drawn.high - 2. * GAP)).into_any_element());
            return rows;
        }
        let mut groups: Vec<Stateful<Div>> = Vec::new();
        let mut group = None;
        for (index, item) in drawn.items.iter().enumerate() {
            if self.rows != Rows::Lines && group.as_ref() != Some(&item.group) {
                let name = self.group(item, cx);
                let place = drawn.groups.get(&name);
                let heading = heading(name.clone())
                    .when(group.is_some(), |heading| heading.mt(px(GAP)))
                    .when_some(place, |heading, place| heading.translate(px(0.), px(place.off(now))).fade(whole * place.shown(now)));
                let named = div().id(ElementId::Name(format!("group-{name}").into())).role(Role::Group).aria_label(name);
                groups.push(named.flex().flex_none().flex_col().child(heading));
                group = Some(item.group.clone());
            }
            let (off, shown) = drawn.rows.get(&item.id).map_or((0., 1.), |place| (place.off(now), place.shown(now)));
            let row = self.row(Some(index), item, &query, off, whole * shown, 0., cx);
            match groups.pop() {
                Some(last) => groups.push(last.child(row)),
                None => rows.push(row),
            }
        }
        rows.extend(groups.into_iter().map(IntoElement::into_any_element));
        rows
    }

    fn footer(&self, cx: &App) -> AnyElement {
        let look = look(cx);
        text(div(), 400, 12., 16.)
            .id("footer")
            .role(Role::ContentInfo)
            .flex()
            .flex_wrap()
            .gap(px(12.))
            .border_t_1()
            .border_color(look.border)
            .px(px(12.))
            .py(px(8.))
            .text_color(look.text_secondary)
            .child(tr("↑ ↓ Navigate", cx))
            .child(tr("↵ Select", cx))
            .when(self.nested, |footer| footer.child(tr("⌫ Back", cx)))
            .child(tr("Esc Close", cx))
            .into_any_element()
    }
}

/// Tells the end to end tests the words that are marked, as a page's `<mark>` had them. The line says them too, so its text
/// leaves these out.
fn told(said: String) -> impl IntoElement {
    let tag = |name: &'static str, value: &str, bounds| InspectedPart { data: vec![(name, value.into())], bounds, ..Default::default() };
    canvas(
        move |bounds, window, _| {
            if window.is_inspected() {
                window.inspects_part(tag("again", "", bounds), |window| {
                    window.inspects_part(tag("tag", "mark", bounds), |window| {
                        window.inspects_part(InspectedPart { text: Some(said), bounds, ..Default::default() }, |_| {});
                    });
                });
            }
        },
        |_, _, _, _| {},
    )
    .absolute()
    .inset_0()
}

/// Where `query` first is in `line`, whatever its case.
fn marked(line: &str, query: &str) -> Option<Range<usize>> {
    if query.is_empty() {
        return None;
    }
    line.char_indices().find_map(|(from, _)| {
        let mut wanted = query.chars().peekable();
        for (at, letter) in line[from..].char_indices() {
            for lower in letter.to_lowercase() {
                wanted.next_if_eq(&lower)?;
            }
            if wanted.peek().is_none() {
                return Some(from..from + at + letter.len_utf8());
            }
        }
        None
    })
}

impl Render for CommandPalette {
    fn render(&mut self, window: &mut Window, cx: &mut Context<CommandPalette>) -> impl IntoElement {
        let since = entering("comes", false, STILL, window, cx);
        let (opacity, rise) = (along(since, duration::FAST, motion::ENTER), if since < STILL { sprung(since, SMOOTH) } else { 1. });
        let header = self.header(window, cx);
        let under = self.under.clone().map(|under| under(window, cx));
        let rows = self.list(window, cx);
        let most = self.most(window);
        let list = div()
            .id("results")
            .role(Role::ListBox)
            .aria_label(tr("Command results", cx))
            .relative()
            .flex()
            .flex_col()
            .max_h(px(most))
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .px(px(8.))
            .py(px(GAP))
            .children(rows);
        let bars = Scrollbars::new("results bars", &self.scroll, ScrollbarAxis::Vertical, Kind::System);
        let list = div().relative().flex().flex_col().child(list).child(bars);
        let list = if self.rows == Rows::Plain {
            let height = self.drawn.as_ref().map_or(EMPTY, |drawn| drawn.high).min(most);
            // The page hears of a new height a frame later.
            let heard = window.use_keyed_state("heard", cx, |_, _| height);
            let goal = if look(cx).reduced_motion { height } else { *heard.read(cx) };
            if goal != height || *heard.read(cx) != height {
                heard.update(cx, |heard, _| *heard = height);
                window.request_animation_frame();
            }
            let height = spring("height", goal, motion::SMOOTH.with_travel(!look(cx).reduced_motion), window, cx);
            div().h(px(height)).overflow_hidden().child(list).into_any_element()
        } else {
            list.into_any_element()
        };
        let back_ring = focus_visible(&self.back, window).then(|| focus_ring(radius::MD, 0., 1., cx));
        let footer = (self.rows == Rows::Actions).then(|| self.footer(cx));
        let look = look(cx);
        let (foreground, secondary) = (look.foreground, look.text_secondary);
        div()
            .relative()
            .translate(px(0.), px((1. - rise) * 6.))
            .fade(opacity)
            .scale_around(0.98 + 0.02 * rise, gpui_kit::point(0.5, 0.))
            .w_full()
            .overflow_hidden()
            .rounded(radius::PANEL)
            .border_1()
            .border_color(look.border)
            .bg(look.surface)
            .shadow(floating())
            .child(header)
            .children(under)
            .when(self.nested, |palette| {
                palette.child(
                    div().flex().child(
                        text(base::Button::new("back"), 400, 12., 16.)
                            .track_focus(&self.back)
                            .relative()
                            .px(px(16.))
                            .py(px(4.))
                            .text_color(secondary)
                            .cursor_pointer()
                            .hover(move |style| style.text_color(foreground))
                            .on_click(cx.listener(|_, _, _, cx| cx.emit(Event::Back)))
                            .child(format!("← {}", tr("Back", cx)))
                            .children(back_ring),
                    ),
                )
            })
            .child(list)
            .children(self.warning.clone().map(|line| text(div(), 400, 12., 16.).id("warning").role(Role::Status).px(px(12.)).text_color(secondary).child(line)))
            .children(footer)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_mark_finds_the_query_whatever_its_case() {
        assert_eq!(marked("let Name = name;", "name"), Some(4..8));
        assert_eq!(marked("Żółw i żółw", "żółw"), Some(0..7));
        assert_eq!(marked("nothing", "name"), None);
        assert_eq!(marked("anything", ""), None);
    }

    #[test]
    fn a_row_is_found_by_all_its_words() {
        let item = Item::new("open", "Open project").group("Projects").description(Some("/code/agent")).keywords(["folder"]);
        assert!(item.answers("project projects".split(' ').next_back().unwrap()));
        assert!(item.answers("agent"));
        assert!(item.answers("folder"));
        assert!(!item.answers("session"));
        assert!(Item::new("loading", "Loading").pinned().answers("session"));
    }
}
