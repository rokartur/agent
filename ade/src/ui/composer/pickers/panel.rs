//! The model button's popover: the providers in a rail, a search over the models of the one in view, and the speed under
//! both. The keyboard stays in the search, and the arrow keys move the row that Enter picks.

use std::rc::Rc;
use std::time::Duration;

use gpui_kit::base::motion::{Transition, transition};
use gpui_kit::base::{self, ElementExt as _, Placement, ScrollbarAxis};
use gpui_kit::component::input::{self, InputEvent, InputState};
use gpui_kit::{ClickEvent, FocusHandle, Focusable as _, MouseButton, MouseDownEvent, ScrollHandle, Stateful, Toggled, point};

use super::*;
use crate::i18n::tr_with;
use crate::ui::keys;
use crate::ui::kit::kbd::Kbd;
use crate::ui::kit::motion;
use crate::ui::kit::overlay::Initial;
use crate::ui::kit::placeholder::{faint, tinted};
use crate::ui::kit::popover::Popover;
use crate::ui::kit::scroll_area::{Kind, Scrollbars};
use crate::ui::kit::toast_stack::{self, Toast};
use crate::ui::kit::tooltip::{Keys, tip, title};
use crate::ui::nav::{Go, Page, go};

const WIDTH: f32 = 360.;
const HIGHEST: f32 = 346.;
/// The search and the line under it.
const HEAD: f32 = 43.;
/// A row and the gap to the next one.
const ROW: f32 = 34.;
const HEADING: f32 = 26.;
/// A button of the rail and the gap to the next one.
const TAB: f32 = 40.;

pub(super) struct Panel {
    search: Entity<InputState>,
    /// The tab of the rail; empty for the favorites.
    pub provider: String,
    pub rail: Vec<FocusHandle>,
    /// The row the arrow keys or the pointer went to; None is where the list starts.
    at: Option<usize>,
    /// The model whose own menu is open.
    managing: Option<String>,
    /// The hidden models are shown too.
    more: bool,
    scroll: ScrollHandle,
    /// The row changed without the pointer and comes into view.
    follows: bool,
    _heard: Vec<Subscription>,
}

/// The rows of the list: the recent models, the others, then the hidden ones when they are shown.
#[derive(Default)]
struct Listed {
    recent: Vec<Choice>,
    rest: Vec<Choice>,
    hidden: Vec<Choice>,
    /// The provider has hidden models, so the list ends with "Show more".
    more: bool,
}

impl Listed {
    fn models(&self) -> impl Iterator<Item = &Choice> {
        self.recent.iter().chain(&self.rest).chain(&self.hidden)
    }

    fn count(&self) -> usize {
        self.models().count() + usize::from(self.more)
    }

    fn height(&self) -> f32 {
        let headings = if self.recent.is_empty() { 0 } else { 1 + usize::from(!self.rest.is_empty()) };
        self.count() as f32 * ROW + headings as f32 * HEADING
    }
}

pub(super) fn names(rows: &[Choice]) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    for row in rows {
        let name = models::provider_of(row);
        if !names.iter().any(|known| known == name) {
            names.push(name.into());
        }
    }
    names
}

/// The tabs of the rail: the favorites, then the providers.
fn tabs(rows: &[Choice]) -> Vec<String> {
    std::iter::once(String::new()).chain(names(rows)).collect()
}

/// Where the mark beside the rail's tab at `place` starts. A line stands under the favorites.
fn mark_top(place: usize) -> f32 {
    12. + place as f32 * TAB + if place > 0 { 5. } else { 0. }
}

/// ChatGPT's own page about its usage: these accounts report no limits here.
fn usage(window: &mut Window, cx: &mut App) {
    let opened = host::call(|app| ade_host::providers::chatgpt::provider_chatgpt(app, String::new(), "usage".into()), cx);
    window
        .spawn(cx, async move |cx| {
            if let Err(error) = opened.await {
                let _ = cx.update(|window, cx| toast_stack::show(Toast::error(error), window, cx));
            }
        })
        .detach();
}

impl Pickers {
    fn turn(&mut self, open: bool, window: &mut Window, cx: &mut Context<Self>) {
        if open == self.panel.is_some() {
            return;
        }
        keys::values(window, [("modelPickerOpen", open)], cx);
        if !open {
            self.leaving = self.panel.take();
            if let Some(panel) = &mut self.leaving {
                panel._heard.clear();
                panel.managing = None;
            }
            cx.emit(PickerEvent::Back);
            cx.notify();
            return;
        }
        let search = cx.new(|cx| InputState::new(window, cx).placeholder(tr("Search models...", cx)));
        let written = cx.subscribe(&search, |this: &mut Self, _, event, cx| {
            if let (InputEvent::Change, Some(panel)) = (event, &mut this.panel) {
                panel.at = None;
                panel.scroll.set_offset(Default::default());
                cx.notify();
            }
        });
        let this = cx.entity().downgrade();
        let pressed = cx.intercept_keystrokes(move |event, window, cx| {
            if !keys::taken(cx) && this.update(cx, |this, cx| this.panel_key(&event.keystroke, window, cx)).unwrap_or(false) {
                keys::take(cx);
            }
        });
        let rows = self.rows(cx);
        let provider = self.first_provider(&rows);
        self.error = SharedString::default();
        self.leaving = None;
        self.ask_limits(cx);
        let rail = (0..=names(&rows).len()).map(|_| cx.focus_handle()).collect();
        self.panel = Some(Panel { search, provider, rail, at: None, managing: None, more: false, scroll: ScrollHandle::new(), follows: true, _heard: vec![written, pressed] });
        cx.notify();
    }

    fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.turn(false, window, cx);
    }

    /// Opens the models, with the keyboard in their search, or closes them.
    pub fn toggle_models(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.panel.is_some() || !self.session.disabled && self.model().is_some() {
            self.turn(self.panel.is_none(), window, cx);
        }
    }

    /// A command of the keymap that is the open popover's: the next provider, or the model at a place.
    pub fn command(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(panel) = &self.panel else { return };
        if let Some(place) = id.strip_prefix("modelPicker.jump.").and_then(|place| place.parse::<usize>().ok()) {
            let picked = place.checked_sub(1).and_then(|at| self.listed(cx).models().nth(at).map(|row| row.value.clone()));
            if let Some(value) = picked {
                self.pick(&value, false, window, cx);
            }
            return;
        }
        let tabs = tabs(&self.rows(cx));
        let at = tabs.iter().position(|tab| *tab == panel.provider).unwrap_or(0);
        let to = match id {
            "modelPicker.nextProvider" => (at + 1) % tabs.len(),
            "modelPicker.previousProvider" => (at + tabs.len() - 1) % tabs.len(),
            _ => return,
        };
        self.show_provider(tabs[to].clone(), window, cx);
    }

    fn show_provider(&mut self, name: String, window: &mut Window, cx: &mut Context<Self>) {
        let Some(panel) = &mut self.panel else { return };
        (panel.provider, panel.at, panel.more, panel.follows) = (name, None, false, true);
        panel.scroll.set_offset(Default::default());
        let search = panel.search.clone();
        search.update(cx, |search, cx| search.set_value("", window, cx));
        search.focus_handle(cx).focus(window, cx);
        cx.notify();
    }

    fn pick(&mut self, value: &str, parallel: bool, window: &mut Window, cx: &mut Context<Self>) {
        if parallel && self.parallel.read(cx).enabled {
            let config = self.session.config.clone();
            if let Some(last) = self.parallel.update(cx, |parallel, cx| parallel.toggle(&config, value, cx)) {
                self.pick(&last, false, window, cx);
            }
            return;
        }
        self.parallel.update(cx, |parallel, cx| parallel.clear(cx));
        if let Some(option) = self.model().cloned() {
            self.choose(&option, value, cx);
        }
        self.close(window, cx);
    }

    // --- The rows ----------------------------------------------------------------------------------------------------

    /// What the tab of `provider` lists. Only the favorites have recent ones.
    fn tab(&self, provider: &str, rows: &[Choice], cx: &App) -> Listed {
        if provider.is_empty() {
            let (recent, rest) = models::favorite_rows(rows, &models::recent(&self.provider(), cx), &self.favorites(cx));
            return Listed { recent, rest, ..Default::default() };
        }
        let hidden: Vec<Choice> = self.hidden(cx).into_iter().filter(|row| models::provider_of(row) == provider).collect();
        let more = !hidden.is_empty();
        let shown = self.panel.as_ref().is_some_and(|panel| panel.more);
        Listed { recent: Vec::new(), rest: rows.iter().filter(|row| models::provider_of(row) == provider).cloned().collect(), hidden: if shown { hidden } else { Vec::new() }, more }
    }

    fn query(&self, cx: &App) -> String {
        self.panel.as_ref().map(|panel| panel.search.read(cx).value().trim().to_lowercase()).unwrap_or_default()
    }

    fn listed(&self, cx: &App) -> Listed {
        let (rows, query) = (self.rows(cx), self.query(cx));
        if !query.is_empty() {
            let found = |row: &Choice| [&row.name, &row.value, &row.description].iter().any(|words| words.to_lowercase().contains(&query));
            return Listed { rest: rows.into_iter().filter(found).collect(), ..Default::default() };
        }
        self.panel.as_ref().map(|panel| self.tab(&panel.provider, &rows, cx)).unwrap_or_default()
    }

    fn hidden(&self, cx: &App) -> Vec<Choice> {
        let hidden = models::preference(&self.provider(), cx).hidden;
        self.model().map(|option| option.choices.iter().filter(|choice| hidden.contains(&choice.value) && choice.value != option.current).cloned().collect()).unwrap_or_default()
    }

    /// The row Enter picks: the one gone to, else the model in use, else the first.
    fn at(&self, listed: &Listed, cx: &App) -> usize {
        let gone = self.panel.as_ref().and_then(|panel| panel.at).filter(|at| *at < listed.count());
        let current = || self.model().filter(|_| self.query(cx).is_empty()).and_then(|option| listed.models().position(|row| row.value == option.current));
        gone.or_else(current).unwrap_or(0)
    }

    fn panel_key(&mut self, stroke: &Keystroke, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(panel) = &self.panel else { return false };
        let (held, key) = (stroke.modifiers, stroke.key.as_str());
        let shifted = held.shift && held.number_of_modifiers() == 1;
        let plain = !held.modified();
        if let Some(at) = panel.rail.iter().position(|focus| focus.is_focused(window)) {
            let to = match key {
                _ if !plain => return false,
                "right" => {
                    panel.search.focus_handle(cx).focus(window, cx);
                    return true;
                }
                "down" => (at + 1) % panel.rail.len(),
                "up" => (at + panel.rail.len() - 1) % panel.rail.len(),
                _ => return false,
            };
            panel.rail[to].clone().focus(window, cx);
            return true;
        }
        let search = panel.search.read(cx);
        if !panel.search.focus_handle(cx).is_focused(window) || search.is_composing() {
            return false;
        }
        let empty = search.value().is_empty();
        let listed = self.listed(cx);
        let (at, count) = (self.at(&listed, cx), listed.count());
        let model = listed.models().nth(at).map(|row| row.value.clone());
        match key {
            "d" if held.secondary(cx) && held.number_of_modifiers() == 1 => {
                if let Some(value) = model.filter(|_| !keys::held(cx)) {
                    self.star(&value, cx);
                }
            }
            "tab" if shifted => self.go_to_rail(window, cx),
            "left" if plain && empty => self.go_to_rail(window, cx),
            "right" if plain && empty => self.manage(model, cx),
            "enter" if plain || shifted => {
                if keys::held(cx) || at >= count {
                    return true;
                }
                match model {
                    Some(value) => self.pick(&value, shifted, window, cx),
                    None => self.show_more(cx),
                }
            }
            "down" | "up" if plain => {
                if let Some(panel) = self.panel.as_mut().filter(|_| count > 0) {
                    (panel.at, panel.follows) = (Some(if key == "down" { (at + 1) % count } else { (at + count - 1) % count }), true);
                    cx.notify();
                }
            }
            _ => return false,
        }
        true
    }

    fn go_to_rail(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(panel) = &self.panel else { return };
        let at = tabs(&self.rows(cx)).iter().position(|tab| *tab == panel.provider).unwrap_or(0);
        if let Some(focus) = panel.rail.get(at) {
            focus.clone().focus(window, cx);
        }
    }

    fn manage(&mut self, model: Option<String>, cx: &mut Context<Self>) {
        if let Some(panel) = &mut self.panel {
            panel.managing = model;
            cx.notify();
        }
    }

    /// Shows the hidden models of the provider under its others, or hides them again. The keyboard stays on that row.
    fn show_more(&mut self, cx: &mut Context<Self>) {
        let Some(panel) = &mut self.panel else { return };
        panel.more = !panel.more;
        let last = self.listed(cx).count().saturating_sub(1);
        if let Some(panel) = &mut self.panel {
            (panel.at, panel.follows) = (Some(last), true);
        }
        cx.notify();
    }

    // --- What it looks like ------------------------------------------------------------------------------------------

    /// The model's button with its popover.
    pub(super) fn model_menu(&self, option: &ConfigOption, speed: Option<&ConfigOption>, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let current = option.choices.iter().find(|choice| choice.value == option.current);
        let shown = SharedString::from(current.map_or(option.current.as_str(), models::label).to_string());
        let mark = current.map(|choice| logo(choice, 14.));
        let name = SharedString::from(format!("{}: {shown}", option.name));
        let (disabled, bolts) = (self.session.disabled, speed.and_then(|speed| bolts(&speed.current, 12.)));
        let (this, turned) = (cx.entity(), cx.entity().downgrade());
        let initial = self.panel.as_ref().map_or(Initial::Panel, |panel| Initial::This(panel.search.focus_handle(cx)));
        let speed = speed.cloned().map(Rc::new);
        Popover::new("models")
            .springs()
            .open(self.panel.is_some())
            .on_change(move |open, window, cx| {
                let _ = turned.update(cx, |this, cx| {
                    if !this.session.disabled {
                        this.turn(open, window, cx);
                    }
                });
            })
            .trigger(move |trigger| PickerButton {
                id: "trigger".into(),
                trigger,
                name,
                icon: mark,
                label: shown.clone(),
                after: bolts,
                tip: shown,
                keys: Some(Keys::Command("ade::PickModel".into())),
                disabled,
            })
            .content(move |_, window, cx| Self::draw(&this, speed, window, cx))
            .initial_focus(initial)
            .side(Side::Top)
            .align(Align::Start)
            .offset(8.)
            .flex()
            .flex_col()
            .w(px(WIDTH).min(window.viewport_size().width * 0.9))
            .max_w(px(WIDTH))
            .max_h_full()
            .p_0()
            .overflow_hidden()
            .into_any_element()
    }

    /// What the popover holds, open or on its way out.
    fn draw(this: &Entity<Self>, speed: Option<Rc<ConfigOption>>, window: &mut Window, cx: &mut App) -> AnyElement {
        if this.read(cx).panel.is_some() {
            return Self::draw_open(this, speed, window, cx);
        }
        this.update(cx, |this, _| this.panel = this.leaving.take());
        let drawn = Self::draw_open(this, speed, window, cx);
        this.update(cx, |this, _| this.leaving = this.panel.take());
        drawn
    }

    fn draw_open(this: &Entity<Self>, speed: Option<Rc<ConfigOption>>, window: &mut Window, cx: &mut App) -> AnyElement {
        let pickers = this.read(cx);
        let rows = pickers.rows(cx);
        let tabs = tabs(&rows);
        // It is as high as its longest tab, so that going through them does not move it.
        let longest = tabs.iter().map(|tab| pickers.tab(tab, &rows, cx).height()).fold(ROW, f32::max);
        let height = (HEAD + 16. + longest).max(mark_top(tabs.len()) + 40.).min(HIGHEST);
        let rail = Self::rail(this, &rows, tabs, window, cx);
        let list = Self::list(this, window, cx);
        let line = fade(look(cx).border, 0.7);
        let list = div().flex().flex_1().flex_col().min_w_0().min_h_0().border_l_1().border_color(line).child(list);
        let body = div().flex().min_h_0().h(px(height)).child(rail).child(list);
        text(div(), 400, 14., 20.).id("browser").data("model-picker-content", "").flex().flex_col().min_h_0().max_h_full().child(body).children(Self::foot(this, speed, window, cx)).into_any_element()
    }

    /// The favorites and the providers.
    fn rail(this: &Entity<Self>, rows: &[Choice], tabs: Vec<String>, window: &mut Window, cx: &mut App) -> AnyElement {
        let Some(panel) = &this.read(cx).panel else { return div().into_any_element() };
        let (provider, focuses) = (panel.provider.clone(), panel.rail.clone());
        let chosen = tabs.iter().position(|tab| *tab == provider).filter(|_| this.read(cx).query(cx).is_empty());
        let mark = chosen.map(|place| {
            let top = transition("rail mark", mark_top(place), Transition::new(Duration::from_millis(200)).easing(motion::easing(motion::EASE_OUT)), window, cx);
            div().absolute().right(px(4.)).top(px(top)).h(px(20.)).w(px(3.)).rounded_full().bg(look(cx).accent)
        });
        let line = fade(look(cx).border, 0.7);
        let side = |button: Stateful<gpui_kit::Div>, words: SharedString| Tooltip::text(words).side(Placement::Left).on(button);
        let buttons: Vec<AnyElement> = tabs
            .into_iter()
            .zip(focuses)
            .enumerate()
            .map(|(at, (name, focus))| {
                let label = if name.is_empty() { tr("Favorites", cx) } else { name.clone().into() };
                let glyph = match rows.iter().find(|row| models::provider_of(row) == name) {
                    Some(row) => logo(row, 20.),
                    None => icon("star-fill", 20.).into_any_element(),
                };
                let pressed = name == provider;
                let (this, first) = (this.clone(), name.is_empty());
                let button = tab_button(("provider", at), label.clone(), &focus, window, cx)
                    .aria_toggled(if pressed { Toggled::True } else { Toggled::False })
                    .track_focus(&focus.tab_stop(pressed))
                    .on_click(move |_, window, cx| this.update(cx, |this, cx| this.show_provider(name.clone(), window, cx)))
                    .child(glyph);
                let line = first.then(|| div().flex_none().h(px(1.)).bg(line));
                div().flex().flex_none().flex_col().gap(px(4.)).child(side(button, label)).children(line).into_any_element()
            })
            .collect();
        let focus = window.use_keyed_state("add provider focus", cx, |_, cx| cx.focus_handle()).read(cx).clone();
        let (adds, words) = (this.clone(), tr("Add provider", cx));
        let add =
            tab_button("add-provider", words.clone(), &focus, window, cx).track_focus(&focus.tab_stop(true)).text_color(look(cx).text_muted).child(icon("plus", 20.)).on_click(move |_, window, cx| {
                adds.update(cx, |this, cx| this.close(window, cx));
                go(Go::Page(Page::Settings(Some("Providers".into()))), window, cx);
            });
        div()
            .id("providers")
            .role(Role::Toolbar)
            .aria_label(tr("Model providers", cx))
            .flex()
            .flex_none()
            .flex_col()
            .w(px(44.))
            .bg(fade(look(cx).surface_muted, 0.3))
            .child(div().id("rail").relative().flex().flex_1().flex_col().min_h_0().gap(px(4.)).p(px(4.)).overflow_y_scroll().children(buttons).children(mark))
            .child(div().flex_none().p(px(4.)).pt_0().child(side(add, words)))
            .into_any_element()
    }

    /// The search and the models it finds.
    fn list(this: &Entity<Self>, window: &mut Window, cx: &mut App) -> AnyElement {
        let pickers = this.read(cx);
        let (Some(panel), Some(option)) = (&pickers.panel, pickers.model()) else { return div().into_any_element() };
        let (search, scroll, current, error) = (panel.search.clone(), panel.scroll.clone(), option.current.clone(), pickers.error.clone());
        let (listed, searching) = (pickers.listed(cx), !pickers.query(cx).is_empty());
        let (at, more) = (pickers.at(&listed, cx), panel.more);
        let all = pickers.rows(cx);
        let state = Rows {
            favorites: pickers.favorites(cx),
            picked: pickers.parallel.read(cx).values(&pickers.session.config).to_vec(),
            managing: panel.managing.clone(),
            hidden: models::preference(&pickers.provider(), cx).hidden,
            twins: twins(&listed),
            all,
            current,
            at,
        };
        let mut drawn = Vec::new();
        let used = listed.recent.len();
        for (place, choice) in listed.models().enumerate() {
            if used > 0 && (place == 0 || place == used) {
                let words = tr(if place == 0 { "Recent" } else { "Favorites" }, cx);
                drawn.push(text(div(), 400, 12., 16.).flex_none().h(px(HEADING)).px(px(8.)).pt(px(6.)).text_color(look(cx).text_muted).child(words).into_any_element());
            }
            drawn.push(Self::row(this, place, choice, &state, cx));
        }
        if listed.more {
            let place = listed.count() - 1;
            let (toggled, words) = (this.clone(), tr(if more { "Show less" } else { "Show more" }, cx));
            let row = Self::line(this, place, place == at, cx).role(Role::MenuItem).aria_label(words.clone()).aria_expanded(more);
            drawn.push(row.text_color(look(cx).text_muted).child(words).on_click(move |_, _, cx| toggled.update(cx, |this, cx| this.show_more(cx))).into_any_element());
        }
        let focused = search.focus_handle(cx).is_focused(window);
        let look = look(cx);
        let mut field = input::Input::new(&search).appearance(false).bordered(false).focus_bordered(false).aria_label(tr("Search models", cx));
        field.style().refine(&text(gpui_kit::StyleRefinement::default(), 400, 14., 20.).h_auto().flex_1().p_0());
        let field = tinted(field, &search, Some(faint(cx)));
        let field = div()
            // Its Mod+D is the row's star, not the command's that has the same.
            .key_context("ModelRow")
            .flex()
            .flex_none()
            .h(px(33.))
            .mt(px(9.))
            .mx(px(12.))
            .items_center()
            .gap(px(6.))
            .border_b_1()
            .border_color(if focused { look.ring } else { fade(look.border, 0.7) })
            .child(div().flex().text_color(look.text_muted).child(icon("search", 16.)))
            .child(field);
        let alert = (!error.is_empty()).then(|| text(div(), 400, 12., 16.).id("star-error").role(Role::Alert).flex_none().px(px(20.)).pt(px(6.)).text_color(look.danger).child(error));
        let none = drawn.is_empty().then(|| {
            let words = if searching { "No models found" } else { "No favorites yet" };
            div().id("no-models").role(Role::Status).p(px(8.)).text_color(look.text_muted).child(tr(words, cx))
        });
        let bars = Scrollbars::new("model bars", &scroll, ScrollbarAxis::Vertical, Kind::System);
        let list = div()
            .id("models")
            .role(Role::Menu)
            .aria_label(tr("Model", cx))
            .flex()
            .flex_col()
            .size_full()
            .gap(px(2.))
            .p(px(8.))
            .pr(px(12.))
            .overflow_y_scroll()
            .track_scroll(&scroll)
            // The search keeps the keyboard.
            .on_mouse_down(MouseButton::Left, |_: &MouseDownEvent, window, _| window.prevent_default())
            .children(none)
            .children(drawn);
        div().flex().flex_1().flex_col().min_h_0().child(field).children(alert).child(div().relative().flex_1().min_h_0().child(list).child(bars)).into_any_element()
    }

    /// A row that is chosen as the pointer comes to it.
    fn line(this: &Entity<Self>, place: usize, chosen: bool, cx: &App) -> Stateful<gpui_kit::Div> {
        let follows = this.read(cx).panel.as_ref().filter(|panel| chosen && panel.follows).map(|panel| panel.scroll.clone());
        let (over, followed) = (this.clone(), this.clone());
        div()
            .id(("model", place))
            .flex()
            .flex_none()
            .min_h(px(ROW - 2.))
            .items_center()
            .gap(px(8.))
            .rounded(radius::CONTROL)
            .px(px(8.))
            .cursor_pointer()
            .when(chosen, |row| row.bg(fade(look(cx).foreground, 0.09)))
            .on_mouse_move(move |_, _, cx| {
                over.update(cx, |this, cx| {
                    if let Some(panel) = this.panel.as_mut().filter(|panel| panel.at != Some(place) && panel.managing.is_none()) {
                        panel.at = Some(place);
                        cx.notify();
                    }
                })
            })
            .when_some(follows, |row, scroll| {
                row.on_prepaint(move |bounds, window, cx| {
                    let view = scroll.bounds();
                    let by = (view.top() + px(8.) - bounds.top()).max(px(0.)) - (bounds.bottom() + px(8.) - view.bottom()).max(px(0.));
                    if by != px(0.) {
                        scroll.set_offset(scroll.offset() + point(px(0.), by));
                        let moved = followed.entity_id();
                        window.on_next_frame(move |_, cx| cx.notify(moved));
                    }
                    followed.update(cx, |this, _| this.panel.iter_mut().for_each(|panel| panel.follows = false));
                })
            })
    }

    fn row(this: &Entity<Self>, place: usize, choice: &Choice, state: &Rows, cx: &mut App) -> AnyElement {
        let value = choice.value.clone();
        let name = SharedString::from(models::label(choice).to_string());
        let (chosen, favorite, managed) = (place == state.at, state.favorites.contains(&value), state.managing.as_ref() == Some(&value));
        let current = value == state.current;
        let hidden = state.hidden.contains(&value);
        // The provider's mark says whose it is; two of one name are told apart by the rest of what is known.
        let more = match (hidden && current, state.twins.contains(&name)) {
            (true, _) => tr("Hidden · in use", cx),
            (_, true) => choice.description.clone().into(),
            _ => SharedString::default(),
        };
        let checked = if state.picked.is_empty() { current } else { state.picked.contains(&value) };
        let words = div().flex().flex_1().min_w_0().items_center().gap(px(8.)).child(two_lines(name.clone(), more.clone(), cx)).when(checked, |words| words.child(icon("check", 14.))).id("name");
        // The account and the context, for the pointer that rests on the name.
        let words = if more.is_empty() && !choice.description.is_empty() { title(words, choice.description.clone().into()) } else { words };
        let (picks, starred, picked) = (this.clone(), this.clone(), value.clone());
        let star = {
            let label = tr_with(if favorite { "Unfavorite {model}" } else { "Favorite {model}" }, &[("model", &name)], cx);
            let color = if favorite { look(cx).warning } else { look(cx).text_muted };
            let (value, shown) = (value.clone(), chosen || favorite);
            let button =
                small(("star", place), label, cx).text_color(color).when(!shown, |star| star.opacity(0.)).child(icon(if favorite { "star-fill" } else { "star" }, 14.)).on_click(move |_, _, cx| {
                    cx.stop_propagation();
                    starred.update(cx, |this, cx| this.star(&value, cx));
                });
            tip(button, tr(if favorite { "Remove from favorites" } else { "Add to favorites" }, cx))
        };
        let manage = (chosen || managed).then(|| Self::manage_menu(this, place, &value, &name, managed, state, cx));
        let jump = Some(place + 1).filter(|place| *place <= 9).and_then(|place| keys::hint(&format!("modelPicker.jump.{place}"), cx));
        let (menus, menu) = (this.clone(), value.clone());
        Self::line(this, place, chosen, cx)
            .data("model-picker-row", "")
            .role(Role::MenuItemRadio)
            .aria_toggled(if checked { Toggled::True } else { Toggled::False })
            .aria_label(name)
            .on_click(move |event: &ClickEvent, window, cx| picks.update(cx, |this, cx| this.pick(&picked, event.modifiers().shift, window, cx)))
            .on_mouse_down(MouseButton::Right, move |_, _, cx| menus.update(cx, |this, cx| this.manage(Some(menu.clone()), cx)))
            .child(div().flex().flex_none().when(!current, |mark| mark.opacity(0.85)).child(logo(choice, 16.)))
            .child(words)
            .child(div().flex().flex_none().items_center().gap(px(4.)).children(manage).child(star).children(jump.map(Kbd::text)))
            .into_any_element()
    }

    /// The model's place in the list, and whether the list shows it.
    fn manage_menu(this: &Entity<Self>, place: usize, value: &str, name: &SharedString, open: bool, state: &Rows, cx: &App) -> AnyElement {
        let label = tr_with("Manage {model}", &[("model", name)], cx);
        let moves = [false, true].map(|down| neighbour(&state.all, &state.favorites, value, down).is_some());
        let hidden = state.hidden.iter().any(|known| known == value);
        let (does, turned, value) = (this.clone(), this.clone(), Rc::<str>::from(value));
        let managed = value.clone();
        let content = move |items: Items, _: &mut Window, cx: &mut App| {
            let does = |what: fn(&mut Pickers, &str, &mut Context<Pickers>)| {
                let (this, value) = (does.clone(), value.clone());
                move |_: &mut Window, cx: &mut App| this.update(cx, |this, cx| what(this, &value, cx))
            };
            items
                .item(Item::new(tr("Move up", cx)).disabled(!moves[0]).on_select(does(|this, value, cx| this.move_by(value, false, cx))))
                .item(Item::new(tr("Move down", cx)).disabled(!moves[1]).on_select(does(|this, value, cx| this.move_by(value, true, cx))))
                .item(Item::new(tr(if hidden { "Show model" } else { "Hide model" }, cx)).on_select(does(|this, value, cx| this.hide(value, cx))))
        };
        let search = this.read(cx).panel.as_ref().map(|panel| panel.search.focus_handle(cx));
        let color = look(cx).text_muted;
        let button = small("trigger", label, cx).text_color(color).child(icon("ellipsis", 14.));
        let menu = search
            .iter()
            .fold(Menu::new(("manage", place)), Menu::return_focus)
            .trigger(move |trigger| button.aria_expanded(trigger.open).track_focus(&trigger.focus.tab_stop(false)))
            .content(content)
            .side(Side::Right)
            .align(Align::Start)
            .offset(6.)
            .open(open)
            .on_change(move |open, _, cx| turned.update(cx, |this, cx| this.manage(open.then(|| managed.to_string()), cx)));
        // A press on it is not one on the row.
        div().id("manage").flex().flex_none().on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation()).on_click(|_, _, cx| cx.stop_propagation()).child(menu).into_any_element()
    }

    /// The speed, and what there is to know about the models.
    fn foot(this: &Entity<Self>, speed: Option<Rc<ConfigOption>>, window: &mut Window, cx: &mut App) -> Option<AnyElement> {
        let pickers = this.read(cx);
        let (chatgpt, several) = (pickers.session.chatgpt, pickers.parallel.read(cx).enabled);
        // The limit is that of the row gone to, else that of the model in use.
        let limited = pickers.has_limits(cx);
        if speed.is_none() && !chatgpt && !several && !limited {
            return None;
        }
        let listed = pickers.listed(cx);
        let row = listed.models().nth(pickers.at(&listed, cx)).cloned();
        let current = || pickers.model().and_then(|option| option.choices.iter().find(|choice| choice.value == option.current)).cloned();
        let limit = row.or_else(current).filter(|_| limited).and_then(|choice| Self::limit_line(this, &choice, cx));
        // Beside three speeds there is no room for it, so it has a line of its own, there also for a model without limits.
        let limit = match &speed {
            Some(speed) if limited && speed.choices.len() > 2 => Some(div().flex().w_full().h(px(24.)).items_center().children(limit).into_any_element()),
            _ => limit,
        };
        let speed = speed.map(|speed| speeds(this, speed, window, cx));
        let muted = look(cx).text_muted;
        let plan = chatgpt.then(|| {
            let (closes, words) = (this.clone(), tr("Manage usage", cx));
            let button = small("usage", words.clone(), cx).w_auto().px(px(6.)).gap(px(4.)).text_color(muted).child(icon("external-link", 12.)).child(words).on_click(move |_, window, cx| {
                usage(window, cx);
                closes.update(cx, |this, cx| this.close(window, cx));
            });
            div().flex().flex_1().items_center().justify_between().gap(px(8.)).child(plan_label(cx)).child(button)
        });
        let hint = several.then(|| div().text_color(muted).child(tr("Shift-click models to run in separate worktrees.", cx)));
        let look = look(cx);
        Some(
            text(div(), 400, 12., 16.)
                .flex()
                .flex_none()
                .flex_wrap()
                .items_center()
                .gap(px(8.))
                .border_t_1()
                .border_color(fade(look.border, 0.7))
                .bg(fade(look.surface_muted, 0.4))
                // As high without a line as with one, so that going over the models does not move them.
                .min_h(px(41.))
                .px(px(12.))
                .py(px(8.))
                .children(limit)
                .children(speed)
                .children(plan)
                .children(hint)
                .into_any_element(),
        )
    }
}

/// What the rows are drawn from.
struct Rows {
    /// Every model shown, in its order.
    all: Vec<Choice>,
    favorites: BTreeSet<String>,
    hidden: Vec<String>,
    /// The models the next message goes to, when there are several.
    picked: Vec<String>,
    managing: Option<String>,
    /// The names more than one row has.
    twins: BTreeSet<SharedString>,
    current: String,
    at: usize,
}

fn twins(listed: &Listed) -> BTreeSet<SharedString> {
    let mut seen = BTreeSet::new();
    listed.models().map(models::label).filter(|name| !seen.insert(*name)).map(|name| name.to_string().into()).collect()
}

/// A square button of the rail.
fn tab_button(id: impl Into<ElementId>, label: SharedString, focus: &FocusHandle, window: &Window, cx: &App) -> Stateful<gpui_kit::Div> {
    let ring = focus_visible(focus, window).then(|| focus_ring(radius::MD, 0., -2., cx));
    let over = fade(look(cx).foreground, 0.1);
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(label)
        .relative()
        .flex()
        .flex_none()
        .size(px(TAB - 4.))
        .items_center()
        .justify_center()
        .rounded(radius::MD)
        .cursor_pointer()
        .transition_colors(duration::FAST)
        .hover(move |style| style.bg(over))
        .children(ring)
}

/// A small button in a row or under the list.
fn small(id: impl Into<ElementId>, label: SharedString, cx: &App) -> Stateful<gpui_kit::Div> {
    let (over, foreground) = (fade(look(cx).foreground, 0.1), look(cx).foreground);
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(label)
        .flex()
        .flex_none()
        .size(px(24.))
        .items_center()
        .justify_center()
        .rounded(px(6.))
        .cursor_pointer()
        .transition_colors(duration::FAST)
        .hover(move |style| style.bg(over).text_color(foreground))
}

/// The speeds side by side.
fn speeds(this: &Entity<Pickers>, speed: Rc<ConfigOption>, window: &mut Window, cx: &mut App) -> AnyElement {
    let count = speed.choices.len();
    let focuses = window.use_keyed_state("speed focus", cx, |_, _| Vec::<FocusHandle>::new());
    let focuses = focuses.update(cx, |focuses, cx| {
        focuses.resize_with(count, || cx.focus_handle());
        focuses.clone()
    });
    let look = look(cx);
    let (foreground, muted, on) = (look.foreground, look.text_muted, fade(look.foreground, 0.12));
    let segments = speed.choices.iter().zip(focuses).enumerate().map(|(at, (choice, focus))| {
        let (chosen, name) = (choice.value == speed.current, SharedString::from(models::label(choice).to_string()));
        let ring = focus_visible(&focus, window).then(|| focus_ring(px(6.), 0., 1., cx));
        let (this, option, value) = (this.clone(), speed.clone(), choice.value.clone());
        let segment = base::Button::new(("speed", at))
            .track_focus(&focus)
            .accessibility_label(name.clone())
            .role(Role::RadioButton)
            .aria_toggled(if chosen { Toggled::True } else { Toggled::False })
            .relative()
            .flex()
            .h(px(24.))
            .items_center()
            .gap(px(4.))
            .rounded(px(6.))
            .px(px(8.))
            .cursor_pointer()
            .text_color(if chosen { foreground } else { muted })
            .when(chosen, |segment| segment.bg(on))
            .hover(move |style| style.text_color(foreground))
            .on_click(move |_, _, cx| this.update(cx, |this, cx| this.choose(&option, &value, cx)))
            .children(bolts(&choice.value, 12.))
            .child(name)
            .children(ring);
        match choice.description.as_str() {
            "" => segment.into_any_element(),
            words => tip(segment, words.to_string().into()).into_any_element(),
        }
    });
    let segments: Vec<_> = segments.collect();
    div().id("speeds").role(Role::RadioGroup).aria_label(tr("Speed", cx)).flex().flex_none().rounded(px(8.)).bg(look.surface_muted).p(px(2.)).children(segments).into_any_element()
}

/// The label that says why the speed options are missing.
fn plan_label(cx: &App) -> impl IntoElement {
    let why = tr("Fast and Ultrafast are unavailable with this ChatGPT connection. Use an existing Codex CLI login for speed options your account supports.", cx);
    let label =
        text(div(), 400, 12., 16.).id("plan").aria_label(why.clone()).flex().items_center().gap(px(8.)).text_color(look(cx).text_muted).child(brand("openai", 14.)).child(tr("Using ChatGPT plan", cx));
    tip(label, why)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn choice(value: &str) -> Choice {
        serde_json::from_value(serde_json::json!({ "value": value, "name": value, "description": "" })).unwrap()
    }

    #[test]
    fn the_rail_has_each_provider_once_after_the_favorites() {
        assert_eq!(tabs(&["x/a", "y/b", "x/c", "d"].map(choice)), ["", "x", "y", "Models"]);
        assert_eq!([mark_top(0), mark_top(1), mark_top(2)], [12., 57., 97.]);
    }

    #[test]
    fn a_list_counts_its_headings_and_its_last_row() {
        let rows = |names: &[&str]| names.iter().map(|name| choice(name)).collect::<Vec<_>>();
        let listed = Listed { recent: rows(&["a"]), rest: rows(&["b", "c"]), hidden: Vec::new(), more: true };
        assert_eq!((listed.count(), listed.height()), (4, 4. * ROW + 2. * HEADING));
    }

    #[test]
    fn only_rows_of_one_name_say_more() {
        let listed = Listed { rest: vec![choice("a"), choice("b"), Choice { value: "c".into(), ..choice("a") }], ..Default::default() };
        assert_eq!(twins(&listed).into_iter().collect::<Vec<_>>(), ["a"]);
    }
}
