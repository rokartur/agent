//! The composer's pickers (`composer-controls.tsx`, `model-picker.tsx`): the agent, and the agent's own, the model,
//! effort, permission mode and what else it offers. A wide composer shows each as a button with its menu. A narrow one
//! folds them into one menu, after T3 Code's `CompactComposerControlsMenu.tsx` at 3f4e5a2. Copyright (c) 2026 T3 Tools
//! Inc. MIT license in ade/web/public/licenses/t3-code-MIT.txt.

use std::cell::Cell;
use std::collections::BTreeSet;
use std::rc::Rc;
use std::time::Duration;

use ade_core::event::ConfigOption;
use ade_host::shell::AppHandle;
use gpui_kit::base::ElementExt as _;
use gpui_kit::component::input::{self, InputEvent, InputState};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Bounds, Context, ElementId, Entity, EventEmitter, FocusHandle, Focusable as _, Keystroke, MouseMoveEvent, Pixels, Role, ScrollHandle, SharedString, Subscription, Task, Window,
    canvas, div, point, px, relative,
};
use serde_json::Value;

use super::models::{self, Choice, Harness};
use super::parallel::Parallel;
use crate::host;
use crate::i18n::{tr, tr_with};
use crate::look::{duration, fade, look, page, radius, raised, text};
use crate::query::{self, Held};
use crate::ui::icons::{brand, icon};
use crate::ui::keys;
use crate::ui::kit::menu::{Item, Items, Menu};
use crate::ui::kit::overlay::{self, Align, Initial, Side, Trigger};
use crate::ui::kit::placeholder::{faint, tinted};
use crate::ui::kit::popover::Popover;
use crate::ui::kit::toast_stack::{self, Toast};
use crate::ui::kit::tooltip::{Tooltip, tip};
use crate::ui::kit::{focus_ring, focus_visible, kbd::Kbd};

const MODE_KEYS: &str = "mod+shift+a";
const FAVORITES: &str = "settings/favorite-models";

pub enum PickerEvent {
    /// The session moves to the agent with this command line.
    Agent(String),
    /// A choice of one of the agent's pickers. The composer asks before it allows full access.
    Option(ConfigOption, String),
    /// A menu closed: the message field has the keyboard again.
    Back,
}

/// What the composer knows of its session.
#[derive(Clone, Default, PartialEq)]
pub struct Session {
    pub agents: Vec<Harness>,
    /// The command line of the session's agent.
    pub agent: Vec<String>,
    pub config: Vec<ConfigOption>,
    /// Codex runs on the account's ChatGPT connection, which has no speed options.
    pub chatgpt: bool,
    pub compact: bool,
    pub disabled: bool,
}

pub struct Pickers {
    session: Session,
    parallel: Entity<Parallel>,
    /// A model and an effort picked together: the effort follows once the agent has changed to the model.
    wanted: Option<(String, String)>,
    favorites: Held<Vec<String>>,
    /// The favorite being written, and why the last one was not.
    starring: bool,
    error: SharedString,
    panel: Option<Panel>,
    /// The menu that closed, shown as it was while it fades.
    leaving: Option<Panel>,
    /// The effort's own menu, opened by its command.
    effort: bool,
    _heard: [Subscription; 2],
}

/// The open menu with the models in it: the model's own, or the one a narrow composer folds everything into.
struct Panel {
    search: Entity<InputState>,
    /// The tab of the rail; empty for the favorites.
    provider: String,
    /// The panel's own focus, which it has until a row or the search takes it.
    list: FocusHandle,
    /// It opened by its shortcut, with the keyboard in the search.
    searches: bool,
    /// The row the keyboard or the pointer is on, and the focus of each.
    at: Option<usize>,
    focus: Vec<FocusHandle>,
    rail: Vec<FocusHandle>,
    /// The row under the pointer: it shows its effort levels.
    over: Option<String>,
    /// The model whose side menu is open, empty for the hidden models' own, and where its row is.
    managing: Option<String>,
    managed: Rc<Cell<Bounds<Pixels>>>,
    /// The pointer rests on a row with a side menu, which opens it.
    rests: Option<Task<()>>,
    scroll: ScrollHandle,
    /// The keyboard moved to another row, which comes into view.
    follows: bool,
    _heard: Vec<Subscription>,
}

/// A control of the panel, in the order the arrow keys pass them.
#[derive(Clone, Debug, PartialEq)]
enum Act {
    Agent(String),
    /// A choice of the picker at this place.
    Pick(usize, String),
    Model(String),
    Star(String),
    Manage(String),
    Hidden,
    Usage,
}

impl EventEmitter<PickerEvent> for Pickers {}

/// The mark of a provider where Agent ships one (ade/assets/brands).
pub fn brand_of(provider: &str) -> Option<&'static str> {
    Some(match provider {
        "anthropic" => "claude",
        "openai-codex" | "codex" | "openai" => "openai",
        "xai" | "grok" => "grok",
        "google" | "gemini" => "gemini",
        "agent" => "agent",
        "cursor" => "cursor",
        "deepseek" => "deepseek",
        "geminicli" => "geminicli",
        "kimi" => "kimi",
        "mistral" => "mistral",
        "opencode" => "opencode",
        "qwen" => "qwen",
        _ if provider.starts_with("claude") => "claude",
        _ => return None,
    })
}

fn is_full_access(value: &str) -> bool {
    matches!(value, "full-access" | "bypassPermissions")
}

fn starred(app: &AppHandle) -> Result<Vec<String>, String> {
    let view = ade_host::settings::settings_view(app.state(), None);
    let field = view.pages.iter().flat_map(|page| &page.fields).find(|field| field.path == ["favorite_models"]);
    let list = field.and_then(|field| field.value.as_array()).ok_or("Cannot read favorite models.")?;
    Ok(list.iter().filter_map(Value::as_str).map(str::to_string).collect())
}

impl Pickers {
    pub fn new(parallel: Entity<Parallel>, cx: &mut Context<Pickers>) -> Pickers {
        let favorites = query::blocking(FAVORITES, |app| starred(&app), cx);
        let heard = [query::watch(&favorites, cx), cx.observe(&parallel, |_, _, cx| cx.notify())];
        Pickers { session: Session::default(), parallel, wanted: None, favorites, starring: false, error: SharedString::default(), panel: None, leaving: None, effort: false, _heard: heard }
    }

    pub fn session(&mut self, session: Session, cx: &mut Context<Self>) {
        if self.session == session {
            return;
        }
        let before = self.rows(cx).len();
        self.session = session;
        // The panel was opened before the agent told its models.
        if before == 0 && self.panel.is_some() {
            let rows = self.rows(cx);
            let provider = self.first_provider(&rows);
            if let Some(panel) = &mut self.panel {
                panel.provider = provider;
                panel.rail = (0..=names(&rows).len()).map(|_| cx.focus_handle()).collect();
            }
        }
        if let Some((model, effort)) = &self.wanted
            && self.model().is_some_and(|option| option.current == *model)
        {
            if let Some(option) = models::effort_to_apply(&self.session.config, model, effort) {
                cx.emit(PickerEvent::Option(option.clone(), effort.clone()));
            }
            self.wanted = None;
        }
        cx.notify();
    }

    /// The tab the panel opens with: that of the model in use.
    fn first_provider(&self, rows: &[Choice]) -> String {
        let current = self.model().and_then(|option| rows.iter().find(|row| row.value == option.current)).or(rows.first());
        current.map(|row| models::provider_of(row).to_string()).unwrap_or_default()
    }

    fn model(&self) -> Option<&ConfigOption> {
        self.session.config.iter().find(|option| option.category == "model")
    }

    fn provider(&self) -> String {
        models::provider_name(&self.session.agents, &self.session.agent)
    }

    fn favorites(&self, cx: &App) -> BTreeSet<String> {
        let prefix = self.provider() + "/";
        self.favorites.data(cx).iter().flat_map(|list| list.iter()).filter_map(|model| model.strip_prefix(&prefix)).map(str::to_string).collect()
    }

    fn rows(&self, cx: &App) -> Vec<Choice> {
        self.model().map(|option| models::ordered(option, &models::preference(&self.provider(), cx), &self.favorites(cx))).unwrap_or_default()
    }

    // --- What a choice does ------------------------------------------------------------------------------------------

    fn choose(&mut self, option: &ConfigOption, value: &str, cx: &mut Context<Self>) {
        self.wanted = None;
        if option.category == "model" {
            models::record_model(&self.provider(), value, cx);
        }
        cx.emit(PickerEvent::Option(option.clone(), value.into()));
        cx.notify();
    }

    fn choose_with_effort(&mut self, model: &str, effort: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(option) = self.model().cloned() else { return };
        self.parallel.update(cx, |parallel, cx| parallel.clear(cx));
        if option.current == model {
            if let Some(levels) = models::effort_of(&self.session.config).filter(|levels| levels.current != effort).cloned() {
                self.choose(&levels, effort, cx);
            }
        } else {
            self.choose(&option, model, cx);
            self.wanted = Some((model.into(), effort.into()));
        }
        self.close(window, cx);
    }

    /// The picker of `category` goes to its next choice, or the one before. What it chose, for a screen reader.
    pub fn step(&mut self, category: &str, forward: bool, cx: &mut Context<Self>) -> Option<SharedString> {
        let option = self.session.config.iter().find(|option| option.category == category).filter(|_| !self.session.disabled).cloned()?;
        let next = if category == "model" { models::step(&self.rows(cx), &option.current, forward) } else { models::step(&option.choices, &option.current, forward) }?;
        self.choose(&option, &next.value, cx);
        Some(format!("{}: {}", option.name, models::label(&next)).into())
    }

    /// Mod+Shift+A steps the permission mode, though its button may be folded away.
    pub fn key(&mut self, stroke: &Keystroke, cx: &mut Context<Self>) -> bool {
        let held = stroke.modifiers;
        stroke.key == "a" && held.shift && held.secondary(cx) && !held.alt && held.number_of_modifiers() == 2 && self.step("mode", true, cx).is_some()
    }

    fn star(&mut self, value: &str, cx: &mut Context<Self>) {
        if self.starring {
            return;
        }
        (self.starring, self.error) = (true, SharedString::default());
        cx.notify();
        let name = format!("{}/{value}", self.provider());
        let saved = host::blocking(
            move |app| {
                // Read again before it is changed: another provider or window can have starred a model.
                let mut list = starred(&app)?;
                match list.iter().position(|known| *known == name) {
                    Some(at) => drop(list.remove(at)),
                    None => list.push(name),
                }
                ade_host::settings::set_setting(app.state(), app.state(), None, vec!["favorite_models".into()], Some(list.into()))
            },
            cx,
        );
        cx.spawn(async move |this, cx| {
            let saved = saved.await;
            let _ = this.update(cx, |this, cx| {
                this.starring = false;
                match saved {
                    Ok(()) => query::invalidate("settings", cx),
                    Err(error) => this.error = error.into(),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn hide(&mut self, value: &str, cx: &mut Context<Self>) {
        let provider = self.provider();
        let mut preference = models::preference(&provider, cx);
        match preference.hidden.iter().position(|known| known == value) {
            Some(at) => drop(preference.hidden.remove(at)),
            None => preference.hidden.push(value.into()),
        }
        models::save_preference(&provider, &preference, cx);
        cx.notify();
    }

    /// The model trades places with its neighbour, inside its own half of the list: the favorites or the rest.
    fn move_by(&mut self, value: &str, down: bool, cx: &mut Context<Self>) {
        let rows = self.rows(cx);
        let Some(to) = neighbour(&rows, &self.favorites(cx), value, down) else { return };
        let mut order: Vec<String> = rows.iter().map(|row| row.value.clone()).collect();
        let at = order.iter().position(|known| known == value).unwrap_or(to);
        order.swap(at, to);
        let provider = self.provider();
        let mut preference = models::preference(&provider, cx);
        let rest: Vec<String> = preference.order.iter().filter(|known| !order.contains(known)).cloned().collect();
        preference.order = order.into_iter().chain(rest).collect();
        models::save_preference(&provider, &preference, cx);
        cx.notify();
    }

    fn act(&mut self, act: Act, parallel: bool, window: &mut Window, cx: &mut Context<Self>) {
        match act {
            Act::Agent(command) => {
                self.wanted = None;
                if command != self.session.agent.join(" ") {
                    cx.emit(PickerEvent::Agent(command));
                }
                self.close(window, cx);
            }
            Act::Pick(at, value) => {
                let option = self.session.config[at].clone();
                self.choose(&option, &value, cx);
                self.close(window, cx);
            }
            Act::Model(value) if parallel && self.parallel.read(cx).enabled => {
                let config = self.session.config.clone();
                if let Some(last) = self.parallel.update(cx, |parallel, cx| parallel.toggle(&config, &value, cx)) {
                    self.act(Act::Model(last), false, window, cx);
                }
            }
            Act::Model(value) => {
                self.parallel.update(cx, |parallel, cx| parallel.clear(cx));
                if let Some(option) = self.model().cloned() {
                    self.choose(&option, &value, cx);
                }
                self.close(window, cx);
            }
            Act::Star(value) => self.star(&value, cx),
            Act::Manage(value) => {
                if let Some(panel) = &mut self.panel {
                    panel.managing = Some(value);
                    cx.notify();
                }
            }
            Act::Hidden => {
                if let Some(panel) = &mut self.panel {
                    panel.managing = Some(String::new());
                    cx.notify();
                }
            }
            Act::Usage => {
                usage(window, cx);
                self.close(window, cx);
            }
        }
    }

    /// The name of the session's agent; None for one that is not offered.
    pub fn agent_name(&self) -> Option<String> {
        self.session.agents.iter().find(|harness| harness.command == self.session.agent).map(|harness| harness.name.clone())
    }

    // --- The panel ---------------------------------------------------------------------------------------------------

    fn turn(&mut self, open: bool, window: &mut Window, cx: &mut Context<Self>) {
        if open == self.panel.is_some() {
            return;
        }
        keys::values(window, [("modelPickerOpen", open)], cx);
        if !open {
            self.leaving = self.panel.take();
            if let Some(panel) = &mut self.leaving {
                panel._heard.clear();
                (panel.at, panel.over, panel.managing, panel.rests) = (None, None, None, None);
            }
            cx.emit(PickerEvent::Back);
            cx.notify();
            return;
        }
        let search = cx.new(|cx| InputState::new(window, cx).placeholder(tr("Search models", cx)));
        let written = cx.subscribe(&search, |this: &mut Self, _, event, cx| {
            if let (InputEvent::Change | InputEvent::Focus, Some(panel)) = (event, &mut this.panel) {
                panel.at = None;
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
        let rail = (0..=names(&rows).len()).map(|_| cx.focus_handle()).collect();
        self.leaving = None;
        self.panel = Some(Panel {
            search,
            provider,
            list: cx.focus_handle(),
            searches: false,
            at: None,
            focus: Vec::new(),
            rail,
            over: None,
            managing: None,
            managed: Rc::default(),
            rests: None,
            scroll: ScrollHandle::new(),
            follows: false,
            _heard: vec![written, pressed],
        });
        cx.notify();
    }

    fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.turn(false, window, cx);
    }

    /// Opens the models, with the keyboard in their search, or closes them.
    pub fn toggle_models(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.panel.is_some() {
            return self.close(window, cx);
        }
        if self.session.disabled || self.model().is_none() {
            return;
        }
        self.turn(true, window, cx);
        if let Some(panel) = &mut self.panel {
            panel.searches = true;
        }
    }

    /// Opens or closes the effort levels. A folded composer has them in its one menu, which starts at the current one.
    pub fn toggle_effort(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.session.disabled || models::effort_of(&self.session.config).is_none() {
            return;
        }
        if !self.session.compact {
            self.effort = !self.effort;
            cx.notify();
            return;
        }
        let open = self.panel.is_none();
        self.turn(open, window, cx);
        let acts = if open { self.acts(cx) } else { return };
        let at = |current: bool| {
            acts.iter().position(|act| match act {
                Act::Pick(at, value) => {
                    let option = &self.session.config[*at];
                    option.category == "thought_level" && (!current || option.current == *value)
                }
                _ => false,
            })
        };
        let at = at(true).or_else(|| at(false));
        self.learn(cx);
        if let Some(panel) = &mut self.panel {
            (panel.at, panel.follows) = (at, true);
        }
    }

    /// A command of the keymap that is the open menu's: the next provider, or the model at a place.
    pub fn command(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let rows = self.rows(cx);
        let Some(panel) = &self.panel else { return };
        if let Some(place) = id.strip_prefix("modelPicker.jump.").and_then(|place| place.parse::<usize>().ok()) {
            let shown = self.shown(&rows, cx);
            if let Some(row) = place.checked_sub(1).and_then(|at| shown.0.iter().chain(&shown.1).nth(at)) {
                self.act(Act::Model(row.value.clone()), false, window, cx);
            }
            return;
        }
        let tabs = tabs(&rows);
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
        (panel.provider, panel.at) = (name, None);
        panel.scroll.set_offset(Default::default());
        let search = panel.search.clone();
        search.update(cx, |search, cx| search.set_value("", window, cx));
        search.focus_handle(cx).focus(window, cx);
        cx.notify();
    }

    /// The models the panel lists: the recent ones, then the rest. Only the favorites' tab has recent ones.
    fn shown(&self, rows: &[Choice], cx: &App) -> (Vec<Choice>, Vec<Choice>) {
        let Some(panel) = &self.panel else { return Default::default() };
        let query = panel.search.read(cx).value().trim().to_lowercase();
        if !query.is_empty() {
            let found = |row: &&Choice| [&row.name, &row.value, &row.description].iter().any(|words| words.to_lowercase().contains(&query));
            return (Vec::new(), rows.iter().filter(found).cloned().collect());
        }
        if panel.provider.is_empty() {
            return models::favorite_rows(rows, &models::recent(&self.provider(), cx), &self.favorites(cx));
        }
        (Vec::new(), rows.iter().filter(|row| models::provider_of(row) == panel.provider).cloned().collect())
    }

    fn hidden(&self, cx: &App) -> Vec<Choice> {
        let hidden = models::preference(&self.provider(), cx).hidden;
        self.model().map(|option| option.choices.iter().filter(|choice| hidden.contains(&choice.value) && choice.value != option.current).cloned().collect()).unwrap_or_default()
    }

    /// Every control of the panel after the search field and the rail.
    fn acts(&self, cx: &App) -> Vec<Act> {
        let mut acts = Vec::new();
        if self.session.compact {
            acts.extend(self.harnesses().iter().map(|agent| Act::Agent(agent.command.join(" "))));
        }
        for (at, option) in self.session.config.iter().enumerate() {
            if option.category == "model" {
                let (recent, rest) = self.shown(&self.rows(cx), cx);
                acts.extend(recent.iter().chain(&rest).flat_map(|row| [Act::Model(row.value.clone()), Act::Star(row.value.clone()), Act::Manage(row.value.clone())]));
                acts.extend((!self.hidden(cx).is_empty()).then_some(Act::Hidden));
                acts.extend(self.session.chatgpt.then_some(Act::Usage));
            } else if self.session.compact {
                acts.extend(option.choices.iter().map(|choice| Act::Pick(at, choice.value.clone())));
            }
        }
        acts
    }

    pub(super) fn harnesses(&self) -> Vec<Harness> {
        models::harness_choices(&self.session.agents, &self.session.agent)
    }

    fn panel_key(&mut self, stroke: &Keystroke, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(panel) = &mut self.panel else { return false };
        let focused = panel.focus.iter().position(|focus| focus.is_focused(window));
        panel.at = focused.or(panel.at);
        let Some(panel) = &self.panel else { return false };
        let held = stroke.modifiers;
        let searching = panel.search.focus_handle(cx).is_focused(window);
        let (listed, railed) = (focused.is_some() || panel.list.is_focused(window), panel.rail.iter().position(|focus| focus.is_focused(window)));
        if (searching && panel.search.read(cx).is_composing()) || !(searching || listed || railed.is_some()) {
            return false;
        }
        let key = stroke.key.as_str();
        let acts = self.acts(cx);
        if listed && key == "d" && held.secondary(cx) && held.number_of_modifiers() == 1 {
            let model = panel.at.and_then(|at| acts.get(at)).and_then(|act| match act {
                Act::Model(value) | Act::Star(value) | Act::Manage(value) => Some(value.clone()),
                _ => None,
            });
            if let Some(value) = model.filter(|_| !keys::held(cx)) {
                self.star(&value, cx);
            }
            return true;
        }
        let shifted = held.shift && held.number_of_modifiers() == 1;
        if held.modified() && !shifted {
            return false;
        }
        let on_model = panel.at.and_then(|at| acts.get(at)).is_some_and(|act| matches!(act, Act::Model(_) | Act::Star(_) | Act::Manage(_)));
        let to_rail = (key == "tab" && shifted) || (key == "left" && !shifted);
        let has_rail = self.model().is_some();
        if to_rail && has_rail && ((searching && (key == "tab" || panel.search.read(cx).value().is_empty())) || (listed && on_model)) {
            let tabs = tabs(&self.rows(cx));
            let at = tabs.iter().position(|tab| *tab == panel.provider).unwrap_or(0);
            if let Some(focus) = panel.rail.get(at) {
                focus.clone().focus(window, cx);
            }
            return true;
        }
        if let Some(at) = railed {
            let to = match key {
                _ if shifted => return false,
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
        if shifted {
            return false;
        }
        let first = acts.iter().position(|act| matches!(act, Act::Model(_)));
        let count = acts.len();
        match key {
            "enter" if searching => {
                if let Some(at) = first.filter(|_| !keys::held(cx)) {
                    self.act(acts[at].clone(), false, window, cx);
                }
            }
            "down" | "up" if searching => {
                let last = acts.iter().rposition(|act| matches!(act, Act::Model(_)));
                self.go(if key == "down" { first } else { last }, window, cx);
            }
            "down" | "up" if count > 0 => {
                let to = match (panel.at, key == "down") {
                    (None, true) => 0,
                    (None, false) => count - 1,
                    (Some(at), true) => (at + 1) % count,
                    (Some(at), false) => (at + count - 1) % count,
                };
                self.go(Some(to), window, cx);
            }
            "home" | "end" if listed && count > 0 => self.go(Some(if key == "home" { 0 } else { count - 1 }), window, cx),
            "enter" | "space" if listed => {
                if let Some(act) = panel.at.and_then(|at| acts.get(at)).cloned().filter(|_| !keys::held(cx)) {
                    self.act(act, false, window, cx);
                }
            }
            "right" if listed && matches!(panel.at.and_then(|at| acts.get(at)), Some(Act::Manage(_) | Act::Hidden)) => {
                let act = acts[panel.at.expect("a row has the focus")].clone();
                self.act(act, false, window, cx);
            }
            // Typing a letter finds a model by its name, as in every menu.
            letter if listed && letter.chars().count() == 1 => {
                let from = panel.at.map_or(0, |at| at + 1);
                let found = (0..count).map(|step| (from + step) % count).find(|at| self.name_of(&acts[*at]).is_some_and(|name| name.to_lowercase().starts_with(letter)));
                if found.is_none() {
                    return false;
                }
                self.go(found, window, cx);
            }
            _ => return false,
        }
        true
    }

    fn name_of(&self, act: &Act) -> Option<&str> {
        let choice = |option: &'_ ConfigOption, value: &str| option.choices.iter().position(|choice| choice.value == value);
        match act {
            Act::Model(value) => self.model().and_then(|option| Some(models::label(&option.choices[choice(option, value)?]))),
            Act::Pick(at, value) => self.session.config.get(*at).and_then(|option| Some(models::label(&option.choices[choice(option, value)?]))),
            _ => None,
        }
    }

    /// Each row has a focus of its own.
    fn learn(&mut self, cx: &mut Context<Self>) {
        let count = self.acts(cx).len();
        if let Some(panel) = &mut self.panel {
            while panel.focus.len() < count {
                panel.focus.push(cx.focus_handle());
            }
        }
    }

    /// The pointer is on the row `at`: it has the keyboard, unless that is in the search, and its side menu opens.
    fn point(&mut self, at: usize, act: &Act, window: &mut Window, cx: &mut Context<Self>) {
        let Some(panel) = self.panel.as_mut().filter(|panel| panel.at != Some(at)) else { return };
        if panel.focus.iter().any(|focus| focus.is_focused(window)) {
            panel.focus[at].clone().focus(window, cx);
        }
        panel.at = Some(at);
        let act = act.clone();
        panel.rests = matches!(act, Act::Manage(_) | Act::Hidden).then(|| {
            cx.spawn_in(window, async move |this, cx| {
                cx.background_executor().timer(Duration::from_millis(100)).await;
                let _ = this.update_in(cx, |this, window, cx| {
                    if this.panel.as_ref().is_some_and(|panel| panel.at == Some(at)) {
                        this.act(act, false, window, cx);
                    }
                });
            })
        });
        cx.notify();
    }

    fn go(&mut self, to: Option<usize>, window: &mut Window, cx: &mut Context<Self>) {
        self.learn(cx);
        let (Some(panel), Some(at)) = (&mut self.panel, to) else { return };
        (panel.at, panel.follows) = (to, true);
        panel.focus.get(at).unwrap_or(&panel.list).clone().focus(window, cx);
        cx.notify();
    }
}

/// Where a press on Move up or Move down puts the model; None at the end of its half.
fn neighbour(rows: &[Choice], favorites: &BTreeSet<String>, value: &str, down: bool) -> Option<usize> {
    let at = rows.iter().position(|row| row.value == value)?;
    let to = if down { at + 1 } else { at.checked_sub(1)? };
    rows.get(to).filter(|other| favorites.contains(&other.value) == favorites.contains(value)).map(|_| to)
}

fn names(rows: &[Choice]) -> Vec<String> {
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

// --- What they look like ---------------------------------------------------------------------------------------------

/// The bars that stand for an effort level.
fn bars(choices: &[Choice], value: &str) -> Option<AnyElement> {
    let level = models::effort_bars(choices, value)?;
    let bar = |at: usize| div().id(at).data("tag", "span").w(px(2.)).h(px(2. + at as f32 * 2.)).rounded(px(1.)).bg(gpui_kit::black()).opacity(if at <= level { 1. } else { 0.22 });
    Some(div().id("bars").data("effort-bars", value).flex().flex_none().child(Bars { draw: (1..=5).map(bar).collect() }).into_any_element())
}

/// The bars take the color of the text around them, which is known only while they are drawn.
#[derive(IntoElement)]
struct Bars {
    draw: Vec<gpui_kit::Stateful<gpui_kit::Div>>,
}

impl RenderOnce for Bars {
    fn render(self, window: &mut Window, _: &mut App) -> impl IntoElement {
        let color = window.text_style().color;
        div().flex().flex_none().h(px(12.)).items_end().gap(px(1.)).children(self.draw.into_iter().map(move |bar| bar.bg(color)))
    }
}

/// The button of a picker.
#[derive(IntoElement)]
struct PickerButton {
    id: ElementId,
    trigger: Trigger,
    /// "Model: Opus 5.6".
    name: SharedString,
    icon: Option<AnyElement>,
    /// Empty shows the icon alone.
    label: SharedString,
    tip: SharedString,
    keys: Option<&'static str>,
    disabled: bool,
}

impl RenderOnce for PickerButton {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let focus = self.trigger.focus;
        let ring = focus_visible(&focus, window).then(|| focus_ring(radius::MD, 0., 1., cx));
        let look = look(cx);
        let (back, foreground) = (look.surface_muted, look.foreground);
        // The tray keeps its size under a larger interface, but for its icons.
        let button = page::text(div(), 400, 12., 16.)
            .id(self.id)
            .role(Role::Button)
            .aria_label(self.name)
            .aria_expanded(self.trigger.open)
            .relative()
            .flex()
            .min_w_0()
            .max_w(page::px(200.))
            .h(page::px(24.))
            .items_center()
            .gap(page::px(6.))
            .rounded(page::px(6.))
            .px(page::px(7.))
            .text_color(look.text_secondary)
            .track_focus(&focus.tab_stop(!self.disabled))
            .transition_colors(duration::FAST)
            .when(self.disabled, |button| button.opacity(0.45))
            .when(self.trigger.open, |button| button.bg(back).text_color(foreground))
            .when(!self.disabled, |button| button.cursor_pointer().hover(move |style| style.bg(back).text_color(foreground)))
            .children(self.icon.map(|icon| div().flex().flex_none().child(icon)))
            .when(!self.label.is_empty(), |button| button.child(div().min_w_0().truncate().child(self.label)))
            .children(ring);
        let words = self.tip;
        match self.keys {
            Some(keys) => Tooltip::rich(move |_, _| div().flex().items_center().gap(px(6.)).child(words.clone()).child(Kbd::new(keys))).on(button),
            None => tip(button, words),
        }
    }
}

fn heading(words: impl Into<SharedString>, cx: &App) -> gpui_kit::Div {
    text(div(), 400, 12., 16.).flex_none().px(px(8.)).pt(px(6.)).pb(px(4.)).text_color(look(cx).text_muted).child(words.into())
}

fn line(cx: &App) -> AnyElement {
    div().flex_none().mx(px(-4.)).my(px(4.)).h(px(1.)).bg(fade(look(cx).border, 0.5)).into_any_element()
}

/// The color of a row's own look: a label over a description.
fn two_lines(label: SharedString, more: SharedString, cx: &App) -> gpui_kit::Div {
    div()
        .flex()
        .flex_col()
        .min_w_0()
        .child(div().truncate().child(label))
        .when(!more.is_empty(), |words| words.child(text(div(), 400, 12., 16.).truncate().text_color(look(cx).text_muted).child(more)))
}

impl Pickers {
    /// A row of the panel. `at` counts the controls as `acts` lists them.
    fn row(this: &Entity<Self>, at: usize, act: Act, name: SharedString, checked: Option<bool>, content: impl IntoElement, disabled: bool, cx: &App) -> gpui_kit::Stateful<gpui_kit::Div> {
        let chosen = this.read(cx).panel.as_ref().is_some_and(|panel| panel.at == Some(at));
        let follows = this.read(cx).panel.as_ref().filter(|panel| chosen && panel.follows).map(|panel| panel.scroll.clone());
        let followed = this.clone();
        let (focus, managed) = this.read(cx).panel.as_ref().map(|panel| (panel.focus.get(at).cloned(), panel.managed.clone())).unwrap_or_default();
        // The mark of a row with a description stands at its first line.
        let first = matches!(&act, Act::Pick(at, value) if this.read(cx).session.config[*at].choices.iter().any(|choice| choice.value == *value && !choice.description.is_empty()));
        let look = look(cx);
        let (over, picked, rests) = (this.clone(), this.clone(), act.clone());
        let side = match &act {
            Act::Manage(value) => Some(value.as_str()),
            Act::Hidden => Some(""),
            _ => None,
        };
        let opened = side.is_some() && this.read(cx).panel.as_ref().is_some_and(|panel| panel.managing.as_deref() == side);
        div()
            .id(("act", at))
            .role(if checked.is_some() { Role::MenuItemRadio } else { Role::MenuItem })
            .when_some(checked, |row, checked| row.aria_toggled(if checked { gpui_kit::Toggled::True } else { gpui_kit::Toggled::False }))
            .aria_label(name)
            .when_some(focus, |row, focus| row.track_focus(&focus))
            // Its Mod+D is the star's, not the command's that has the same.
            .when(matches!(act, Act::Model(_) | Act::Star(_) | Act::Manage(_)), |row| row.key_context("ModelRow"))
            .when(opened, |row| row.on_prepaint(move |bounds, _, _| managed.set(bounds)))
            .relative()
            .flex()
            .flex_none()
            .min_h(px(32.))
            .items_center()
            .gap(px(8.))
            .rounded(radius::CONTROL)
            .pl(px(10.))
            .pr(px(if checked.is_some() { 32. } else { 12. }))
            .text_color(look.foreground)
            .transition_colors(duration::FAST)
            .when(chosen, |row| row.bg(look.surface_muted))
            .when_some(follows, |row, scroll| {
                row.on_prepaint(move |bounds, window, cx| {
                    let view = scroll.bounds();
                    let by = (view.top() - bounds.top()).max(px(0.)) - (bounds.bottom() - view.bottom()).max(px(0.));
                    if by != px(0.) {
                        scroll.set_offset(scroll.offset() + point(px(0.), by));
                        let moved = followed.entity_id();
                        window.on_next_frame(move |_, cx| cx.notify(moved));
                    }
                    followed.update(cx, |this, _| this.panel.iter_mut().for_each(|panel| panel.follows = false));
                })
            })
            .when(disabled, |row| row.opacity(0.5))
            .when(!disabled, |row| row.cursor_pointer())
            .on_mouse_move(move |_, window, cx| over.update(cx, |this, cx| this.point(at, &rests, window, cx)))
            .when(!disabled, |row| row.on_click(move |event, window, cx| picked.update(cx, |this, cx| this.act(act.clone(), event.modifiers().shift, window, cx))))
            .child(content)
            .when(checked == Some(true), |row| {
                row.child(
                    div()
                        .absolute()
                        .right(px(8.))
                        .top(px(if first { 6. } else { 0. }))
                        .bottom_0()
                        .flex()
                        .when(!first, |mark| mark.items_center())
                        .text_color(look.foreground)
                        .child(icon("check", 16.)),
                )
            })
    }

    fn model_rows(this: &Entity<Self>, option: &ConfigOption, next: &mut usize, cx: &mut App) -> Vec<AnyElement> {
        let pickers = this.read(cx);
        let Some(panel) = &pickers.panel else { return Vec::new() };
        let all = pickers.rows(cx);
        let (recent, rest) = pickers.shown(&all, cx);
        let (favorites, hidden) = (pickers.favorites(cx), models::preference(&pickers.provider(), cx).hidden);
        let picked: Vec<String> = pickers.parallel.read(cx).values(&pickers.session.config).to_vec();
        let effort = models::effort_of(&pickers.session.config).cloned();
        let (over, managing, starring) = (panel.over.clone(), panel.managing.clone(), pickers.starring);
        let sections = option.id == "ade.fx.model";
        let mut drawn = Vec::new();
        let used = recent.len();
        let mut before = None;
        for (place, choice) in recent.into_iter().chain(rest).enumerate() {
            if used > 0 && (place == 0 || place == used) {
                drawn.push(heading(tr(if place == 0 { "Recent" } else { "Favorites" }, cx), cx).into_any_element());
            }
            if sections && !choice.description.is_empty() && before.as_ref() != Some(&choice.description) {
                drawn.push(heading(choice.description.clone(), cx).into_any_element());
            }
            before = Some(choice.description.clone());
            let value = choice.value.clone();
            let name = SharedString::from(models::label(&choice).to_string());
            let (current, favorite) = (value == option.current, favorites.contains(&value));
            let more = SharedString::from(if sections { String::new() } else { choice.description.clone() });
            let words =
                two_lines(name.clone(), more, cx).when(hidden.contains(&value), |words| words.child(text(div(), 400, 12., 16.).text_color(look(cx).text_muted).child(tr("Hidden · in use", cx))));
            let words = div().flex().min_w_0().items_center().gap(px(8.)).when(picked.contains(&value), |row| row.child(icon("check", 14.))).child(words);
            let at = *next;
            *next += 3;
            let main = Self::row(this, at, Act::Model(value.clone()), name.clone(), Some(current), words, false, cx).flex_1().min_w_0();
            let levels = effort.as_ref().filter(|_| current || over.as_ref() == Some(&value)).map(|effort| levels(this, effort, &value, &name, current, cx));
            let star = {
                let label = tr_with(if favorite { "Unfavorite {model}" } else { "Favorite {model}" }, &[("model", &name)], cx);
                let glyph = div().flex().child(icon(if favorite { "star-fill" } else { "star" }, 16.));
                tip(Self::row(this, at + 1, Act::Star(value.clone()), label, None, glyph, starring, cx), tr(if favorite { "Remove favorite" } else { "Add favorite" }, cx))
            };
            let manage = Self::manage(
                this,
                at + 2,
                &value,
                &name,
                managing.as_ref() == Some(&value),
                (neighbour(&all, &favorites, &value, false).is_some(), neighbour(&all, &favorites, &value, true).is_some()),
                hidden.contains(&value),
                cx,
            );
            let hovered = this.clone();
            drawn.push(
                div()
                    .id(("model", at))
                    .data("model-picker-row", "")
                    .flex()
                    .flex_none()
                    .items_center()
                    .on_hover(move |inside, _, cx| {
                        hovered.update(cx, |this, cx| {
                            let Some(panel) = &mut this.panel else { return };
                            if *inside {
                                panel.over = Some(value.clone());
                            } else if panel.over.as_ref() == Some(&value) {
                                panel.over = None;
                            }
                            cx.notify();
                        });
                    })
                    .child(main)
                    .children(levels)
                    .child(star)
                    .child(manage)
                    .into_any_element(),
            );
        }
        drawn
    }

    /// "Manage": the model's place in the list and whether the list shows it.
    fn manage(this: &Entity<Self>, at: usize, value: &str, name: &SharedString, open: bool, moves: (bool, bool), hidden: bool, cx: &App) -> AnyElement {
        let label = tr_with("Manage {model}", &[("model", name)], cx);
        let glyph = div().flex().items_center().gap(px(8.)).child(icon("ellipsis", 16.)).child(div().flex().text_color(look(cx).text_muted).child(icon("chevron-right", 14.)));
        let row = Self::row(this, at, Act::Manage(value.into()), label, None, glyph, false, cx).aria_expanded(open).when(open, |row| row.bg(look(cx).surface_muted));
        if !open {
            return row.into_any_element();
        }
        let (this, value) = (this.clone(), Rc::<str>::from(value));
        let changed = this.clone();
        let content = move |items: Items, _: &mut Window, cx: &mut App| {
            let does = |what: fn(&mut Pickers, &str, &mut Context<Pickers>)| {
                let (this, value) = (this.clone(), value.clone());
                move |window: &mut Window, cx: &mut App| {
                    this.update(cx, |this, cx| {
                        what(this, &value, cx);
                        this.close(window, cx);
                    })
                }
            };
            items
                .item(Item::new(tr("Move up", cx)).disabled(!moves.0).on_select(does(|this, value, cx| this.move_by(value, false, cx))))
                .item(Item::new(tr("Move down", cx)).disabled(!moves.1).on_select(does(|this, value, cx| this.move_by(value, true, cx))))
                .item(Item::new(tr(if hidden { "Show model" } else { "Hide model" }, cx)).on_select(does(|this, value, cx| this.hide(value, cx))))
        };
        side_menu(("manage", at), at, row, content, changed, cx)
    }

    /// What the panel holds, open or on its way out.
    fn draw(this: &Entity<Self>, window: &mut Window, cx: &mut App) -> AnyElement {
        if this.read(cx).panel.is_some() {
            return Self::draw_open(this, window, cx);
        }
        this.update(cx, |this, _| this.panel = this.leaving.take());
        let drawn = Self::draw_open(this, window, cx);
        this.update(cx, |this, _| this.leaving = this.panel.take());
        drawn
    }

    fn draw_open(this: &Entity<Self>, window: &mut Window, cx: &mut App) -> AnyElement {
        this.update(cx, |this, cx| this.learn(cx));
        let pickers = this.read(cx);
        let Some(panel) = &pickers.panel else { return div().into_any_element() };
        // An open side menu has the pointer to itself, so the panel looks for it on the other rows.
        let leaves = panel.managing.is_some().then(|| {
            let (this, scroll, managed) = (this.clone(), panel.scroll.clone(), panel.managed.clone());
            let hear = move |_: Bounds<Pixels>, _: (), window: &mut Window, _: &mut App| {
                window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                    let at = event.position;
                    if phase.capture() && scroll.bounds().contains(&at) && !managed.get().contains(&at) && !overlay::top_holds(at, window, cx) {
                        this.update(cx, |this, cx| {
                            this.panel.iter_mut().for_each(|panel| panel.managing = None);
                            cx.notify();
                        });
                    }
                })
            };
            canvas(|_, _, _| (), hear).absolute().size_0()
        });
        let (session, error, compact) = (pickers.session.clone(), pickers.error.clone(), pickers.session.compact);
        let (list, scroll) = (panel.list.clone(), panel.scroll.clone());
        let agents = if compact { pickers.harnesses() } else { Vec::new() };
        let bars_shown = crate::prefs::get(cx).effort_display == crate::prefs::EffortDisplay::Bars;
        let mut next = 0;
        let mut drawn: Vec<AnyElement> = Vec::new();
        if !agents.is_empty() {
            drawn.push(heading(tr("Agent", cx), cx).into_any_element());
            let current = session.agent.join(" ");
            for agent in agents {
                let command = agent.command.join(" ");
                let name = SharedString::from(agent.name);
                drawn.push(Self::row(this, next, Act::Agent(command.clone()), name.clone(), Some(command == current), name, false, cx).into_any_element());
                next += 1;
            }
        }
        for (at, option) in session.config.iter().enumerate() {
            let model = option.category == "model";
            if !compact && !model {
                continue;
            }
            if compact && !drawn.is_empty() {
                drawn.push(line(cx));
            }
            let title = heading(option.name.clone(), cx).flex().gap(px(4.));
            if !model {
                let shown = (bars_shown && option.category == "thought_level").then(|| bars(&option.choices, &option.current)).flatten();
                drawn.push(title.children(shown).into_any_element());
                for choice in &option.choices {
                    let name = SharedString::from(models::label(choice).to_string());
                    let words = two_lines(name.clone(), choice.description.clone().into(), cx);
                    let row = Self::row(this, next, Act::Pick(at, choice.value.clone()), name, Some(choice.value == option.current), words, false, cx);
                    drawn.push(row.when(!choice.description.is_empty(), |row| row.py(px(6.))).into_any_element());
                    next += 1;
                }
                continue;
            }
            drawn.push(title.into_any_element());
            if this.read(cx).parallel.read(cx).enabled {
                drawn.push(text(div(), 400, 12., 16.).px(px(8.)).py(px(4.)).text_color(look(cx).text_muted).child(tr("Shift-click models to run in separate worktrees.", cx)).into_any_element());
            }
            if !error.is_empty() {
                drawn.push(text(div(), 400, 12., 16.).id("star-error").role(Role::Alert).px(px(8.)).text_color(look(cx).danger).child(error.clone()).into_any_element());
            }
            let rows = Self::model_rows(this, option, &mut next, cx);
            drawn.push(Self::browser(this, rows, window, cx));
            let hidden = this.read(cx).hidden(cx);
            if !hidden.is_empty() {
                drawn.push(Self::hidden_menu(this, next, hidden, cx));
                next += 1;
            }
            if session.chatgpt {
                drawn.push(line(cx));
                drawn.push(div().px(px(8.)).py(px(4.)).child(plan_label(cx)).into_any_element());
                let name = tr("Manage usage", cx);
                let words = div().flex().items_center().gap(px(8.)).child(div().flex().text_color(look(cx).text_muted).child(icon("external-link", 14.))).child(name.clone());
                drawn.push(Self::row(this, next, Act::Usage, name, None, words, false, cx).into_any_element());
                next += 1;
            }
        }
        text(div(), 400, 14., 20.)
            .id("panel")
            .role(Role::Menu)
            .track_focus(&list)
            .flex()
            .flex_col()
            .max_h_full()
            .min_w_0()
            .p(px(4.))
            .overflow_y_scroll()
            .track_scroll(&scroll)
            .children(drawn)
            .children(leaves)
            .into_any_element()
    }

    /// The providers beside the search and its models.
    fn browser(this: &Entity<Self>, rows: Vec<AnyElement>, window: &mut Window, cx: &mut App) -> AnyElement {
        let pickers = this.read(cx);
        let Some(panel) = &pickers.panel else { return div().into_any_element() };
        let (search, provider, focuses) = (panel.search.clone(), panel.provider.clone(), panel.rail.clone());
        let tabs = tabs(&pickers.rows(cx));
        let searching = !search.read(cx).value().trim().is_empty();
        let rail = tabs.into_iter().zip(focuses).enumerate().map(|(at, (name, focus))| {
            let pressed = name == provider;
            let ring = focus_visible(&focus, window).then(|| focus_ring(radius::MD, 0., -2., cx));
            let back = look(cx).surface_muted;
            let label = if name.is_empty() { tr("Favorites", cx) } else { name.clone().into() };
            let (this, shown) = (this.clone(), name.clone());
            let button = text(div(), 400, 12., 16.)
                .id(("provider", at))
                .role(Role::Button)
                .aria_label(label.clone())
                .aria_toggled(if pressed { gpui_kit::Toggled::True } else { gpui_kit::Toggled::False })
                .track_focus(&focus.tab_stop(pressed))
                .relative()
                .flex()
                .flex_none()
                .min_h(px(28.))
                .min_w_0()
                .items_center()
                .rounded(radius::MD)
                .px(px(8.))
                .cursor_pointer()
                .transition_colors(duration::FAST)
                .when(pressed, |tab| tab.bg(back))
                .hover(move |style| style.bg(back))
                .on_click(move |_, window, cx| this.update(cx, |this, cx| this.show_provider(shown.clone(), window, cx)))
                .child(if name.is_empty() {
                    // It stands on a line of text, whose descent is under it.
                    div().flex().mb(px(4.)).child(icon("star", 16.)).into_any_element()
                } else {
                    div().min_w_0().truncate().child(SharedString::from(name)).into_any_element()
                })
                .children(ring);
            tip(button, label).into_any_element()
        });
        let rail: Vec<_> = rail.collect();
        let focused = search.focus_handle(cx).is_focused(window);
        let ring = focused.then(|| focus_ring(radius::MD, 1., 1., cx));
        let look = look(cx);
        let mut field = input::Input::new(&search).appearance(false).bordered(false).focus_bordered(false).aria_label(tr("Search models", cx));
        field.style().refine(&text(gpui_kit::StyleRefinement::default(), 400, 14., 20.).h_auto().px(px(8.)).py(px(4.)));
        let field = tinted(field, &search, Some(faint(cx)));
        let field = div().relative().flex_none().rounded(radius::MD).border_1().border_color(look.border).child(field).children(ring);
        let none = rows.is_empty().then(|| {
            let words = if searching { "No matching models." } else { "No recent or favorite models." };
            text(div(), 400, 12., 16.).id("no-models").role(Role::Status).p(px(8.)).text_color(look.text_muted).child(tr(words, cx))
        });
        div()
            .flex()
            .flex_none()
            .items_start()
            .gap(px(4.))
            .child(
                div()
                    .id("providers")
                    .role(Role::Toolbar)
                    .aria_label(tr("Model providers", cx))
                    .flex()
                    .flex_none()
                    .flex_col()
                    .gap(px(4.))
                    .max_h(px(256.))
                    .max_w(px(112.))
                    .overflow_y_scroll()
                    .border_r_1()
                    .border_color(look.border)
                    .pr(px(4.))
                    .children(rail),
            )
            .child(div().flex().flex_1().flex_col().min_w_0().child(field).children(none).children(rows))
            .id("browser")
            .data("model-picker-content", "")
            .into_any_element()
    }

    fn hidden_menu(this: &Entity<Self>, at: usize, hidden: Vec<Choice>, cx: &App) -> AnyElement {
        let open = this.read(cx).panel.as_ref().is_some_and(|panel| panel.managing.as_deref() == Some(""));
        let name = tr("Hidden models", cx);
        let words = div().flex().flex_1().items_center().child(name.clone()).child(div().ml_auto().text_color(look(cx).text_muted).child(icon("chevron-right", 14.)));
        let row = Self::row(this, at, Act::Hidden, name, None, words, false, cx).aria_expanded(open).when(open, |row| row.bg(look(cx).surface_muted));
        if !open {
            return row.into_any_element();
        }
        let (this, changed) = (this.clone(), this.clone());
        let content = move |items: Items, _: &mut Window, cx: &mut App| {
            let rows = hidden.iter().map(|choice| {
                let (this, value) = (this.clone(), choice.value.clone());
                Item::new(tr_with("Show {model}", &[("model", &models::label(choice))], cx)).on_select(move |window, cx| {
                    this.update(cx, |this, cx| {
                        this.hide(&value, cx);
                        this.close(window, cx);
                    })
                })
            });
            items.items(rows.collect::<Vec<_>>())
        };
        side_menu("hidden", at, row, content, changed, cx)
    }

    /// The menu of a picker that is no model.
    fn select(&self, at: usize, option: &ConfigOption, cx: &mut Context<Self>) -> AnyElement {
        let current = option.choices.iter().find(|choice| choice.value == option.current);
        let shown = SharedString::from(current.map_or(option.name.as_str(), models::label).to_string());
        let effort = option.category == "thought_level";
        let as_bars = effort && crate::prefs::get(cx).effort_display == crate::prefs::EffortDisplay::Bars;
        let drawn = as_bars.then(|| bars(&option.choices, &option.current)).flatten();
        let alone = drawn.is_some();
        let glyph = drawn.or_else(|| match option.category.as_str() {
            "thought_level" => Some(icon("gauge", 14.).into_any_element()),
            "mode" => Some(icon(if is_full_access(&option.current) { "mode-full-access" } else { "mode-auto" }, 14.).into_any_element()),
            _ => None,
        });
        let title = SharedString::from(option.name.clone());
        let button = {
            let (title, disabled, keys) = (title.clone(), self.session.disabled, (option.category == "mode").then_some(MODE_KEYS));
            let name = SharedString::from(format!("{title}: {shown}"));
            move |trigger| PickerButton { id: "trigger".into(), trigger, name, icon: glyph, label: if alone { SharedString::default() } else { shown }, tip: title, keys, disabled }
        };
        let choices: Vec<(SharedString, SharedString, String, bool)> =
            option.choices.iter().map(|choice| (models::label(choice).to_string().into(), choice.description.clone().into(), choice.value.clone(), choice.value == option.current)).collect();
        let (this, levels, option) = (cx.entity(), option.choices.clone(), Rc::new(option.clone()));
        let content = move |items: Items, _: &mut Window, cx: &mut App| {
            let rows: Vec<Item> = choices
                .iter()
                .map(|(name, more, value, checked)| {
                    let (this, option, picked) = (this.clone(), option.clone(), value.clone());
                    let mut words = div().flex().min_w_0().items_center().gap(px(10.));
                    if as_bars {
                        words = words.children(bars(&levels, value));
                    }
                    let item = Item::new(name.clone()).chosen(*checked);
                    let item = if more.is_empty() { item } else { item.py(px(6.)) };
                    item.child(words.child(two_lines(name.clone(), more.clone(), cx))).on_select(move |_, cx| this.update(cx, |this, cx| this.choose(&option, &picked, cx)))
                })
                .collect();
            items.label(title.clone()).items(rows).min_w(px(192.)).max_w(px(320.))
        };
        let changed = cx.entity().downgrade();
        let menu = Menu::new(("picker", at)).slides().trigger(button).content(content).side(Side::Top).align(Align::Start).offset(8.).disabled(self.session.disabled).on_change(move |open, _, cx| {
            let _ = changed.update(cx, |this, cx| {
                if effort {
                    this.effort = open;
                }
                if !open {
                    cx.emit(PickerEvent::Back);
                }
                cx.notify();
            });
        });
        let menu = if effort { menu.open(self.effort) } else { menu };
        menu.into_any_element()
    }

    fn agent_menu(&self, agents: Vec<Harness>, cx: &mut Context<Self>) -> AnyElement {
        let current = self.session.agent.join(" ");
        let shown = SharedString::from(agents.iter().find(|agent| agent.command.join(" ") == current).map(|agent| agent.name.clone()).unwrap_or_default());
        let (title, disabled, this) = (tr("Agent", cx), self.session.disabled, cx.entity());
        let heading = title.clone();
        Menu::new("agent")
            .slides()
            .trigger(move |trigger| PickerButton { id: "trigger".into(), trigger, name: format!("{title}: {shown}").into(), icon: None, label: shown, tip: title, keys: None, disabled })
            .content(move |items, _, _| {
                let rows = agents.iter().map(|agent| {
                    let (this, command) = (this.clone(), agent.command.join(" "));
                    Item::new(agent.name.clone()).chosen(command == current).on_select(move |window, cx| this.update(cx, |this, cx| this.act(Act::Agent(command.clone()), false, window, cx)))
                });
                items.label(heading.clone()).items(rows.collect::<Vec<_>>()).min_w(px(192.))
            })
            .side(Side::Top)
            .offset(8.)
            .disabled(self.session.disabled)
            .into_any_element()
    }

    /// The panel's button and the panel.
    fn panel_menu(&self, button: impl FnOnce(Trigger) -> AnyElement + 'static, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let (this, turned) = (cx.entity(), cx.entity().downgrade());
        let initial = self.panel.as_ref().map_or(Initial::Panel, |panel| {
            let row = panel.at.and_then(|at| panel.focus.get(at)).unwrap_or(&panel.list);
            Initial::This(if panel.searches { panel.search.focus_handle(cx) } else { row.clone() })
        });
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
            .trigger(button)
            .content(move |_, window, cx| Self::draw(&this, window, cx))
            .initial_focus(initial)
            .side(Side::Top)
            .align(Align::Start)
            .flex()
            .flex_col()
            .min_w(px(256.))
            .max_w(px(480.).min(window.viewport_size().width * 0.9))
            .max_h_full()
            .p_0()
            .shadow(raised())
            .into_any_element()
    }
}

/// A menu to the right of a row, as a submenu opens.
fn side_menu(
    id: impl Into<ElementId>,
    at: usize,
    row: impl IntoElement + 'static,
    content: impl Fn(Items, &mut Window, &mut App) -> Items + 'static,
    pickers: Entity<Pickers>,
    cx: &App,
) -> AnyElement {
    let focus = pickers.read(cx).panel.as_ref().and_then(|panel| panel.focus.get(at).cloned());
    let menu = Menu::new(id);
    focus
        .iter()
        .fold(menu, Menu::return_focus)
        .trigger(move |_| row)
        .content(content)
        .side(Side::Right)
        .align(Align::Start)
        .offset(2.)
        .open(true)
        .on_change(move |open, _, cx| {
            pickers.update(cx, |this, cx| {
                if let Some(panel) = this.panel.as_mut().filter(|_| !open) {
                    panel.managing = None;
                    cx.notify();
                }
            });
        })
        .into_any_element()
}

/// The effort levels on a model's row: one click picks both. For the pointer only, since the arrow keys would otherwise
/// stop at every level of every model; the effort picker has the same choices for the keyboard.
fn levels(this: &Entity<Pickers>, effort: &ConfigOption, model: &str, name: &SharedString, current: bool, cx: &App) -> AnyElement {
    let at = effort.choices.iter().position(|choice| choice.value == effort.current);
    let count = effort.choices.len() as f32;
    let color = look(cx).foreground;
    let bars = effort.choices.iter().enumerate().map(|(index, choice)| {
        let (this, model, value) = (this.clone(), model.to_string(), choice.value.clone());
        let label = SharedString::from(models::label(choice).to_string());
        let on = current && at.is_some_and(|at| index <= at);
        let group = SharedString::from(format!("level-{index}"));
        let bar = div()
            .id(("level", index))
            .role(Role::Button)
            .aria_label(tr_with("Use {model} with {effort} effort", &[("model", name), ("effort", &label)], cx))
            .group(group.clone())
            .flex()
            .h_full()
            .w(px(8.))
            .items_end()
            .cursor_pointer()
            .on_click(move |_, window, cx| this.update(cx, |this, cx| this.choose_with_effort(&model, &value, window, cx)))
            .child(
                div()
                    .w_full()
                    .h(relative(((index as f32 + 1.) * 100. / count).round() / 100.))
                    .rounded(px(4.))
                    .bg(color)
                    .opacity(if on { 0.8 } else { 0.25 })
                    .group_hover(group, |bar| bar.opacity(1.)),
            );
        tip(bar, label).into_any_element()
    });
    div().flex().flex_none().h(px(24.)).items_end().gap(px(2.)).px(px(4.)).children(bars).into_any_element()
}

/// The label that says why the speed options are missing.
fn plan_label(cx: &App) -> impl IntoElement {
    let why = tr("Fast and Ultrafast are unavailable with this ChatGPT connection. Use an existing Codex CLI login for speed options your account supports.", cx);
    let label =
        text(div(), 400, 12., 16.).id("plan").aria_label(why.clone()).flex().items_center().gap(px(8.)).text_color(look(cx).text_muted).child(brand("openai", 14.)).child(tr("Using ChatGPT plan", cx));
    tip(label, why)
}

impl Render for Pickers {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let agents = self.harnesses();
        let disabled = self.session.disabled;
        let row = div().flex().min_w_0().items_center().gap(px(2.));
        if self.session.compact {
            if agents.is_empty() && self.session.config.is_empty() {
                return row;
            }
            let button = move |trigger| MoreButton { trigger, disabled }.into_any_element();
            return row.child(self.panel_menu(button, window, cx));
        }
        let agent = (!agents.is_empty()).then(|| self.agent_menu(agents, cx));
        let config = self.session.config.clone();
        let mut pickers = Vec::new();
        for (at, option) in config.iter().enumerate() {
            if option.category != "model" {
                pickers.push(self.select(at, option, cx));
                continue;
            }
            let current = option.choices.iter().find(|choice| choice.value == option.current);
            let shown = SharedString::from(current.map_or(option.current.as_str(), models::label).to_string());
            let mark = current.and_then(|choice| brand_of(models::provider_of(choice)));
            let name = SharedString::from(format!("{}: {shown}", option.name));
            let button = move |trigger| {
                let icon = mark.map(|mark| brand(mark, 14.).into_any_element());
                PickerButton { id: "trigger".into(), trigger, name, icon, label: shown.clone(), tip: shown, keys: None, disabled }.into_any_element()
            };
            pickers.push(self.panel_menu(button, window, cx));
        }
        row.children(agent).children(pickers)
    }
}

/// The one button of a narrow composer.
#[derive(IntoElement)]
struct MoreButton {
    trigger: Trigger,
    disabled: bool,
}

impl RenderOnce for MoreButton {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let focus = self.trigger.focus;
        let ring = focus_visible(&focus, window).then(|| focus_ring(radius::MD, 0., 1., cx));
        let look = look(cx);
        let (back, foreground) = (look.surface_muted, look.foreground);
        let name = tr("More composer controls", cx);
        let button = div()
            .id("more")
            .role(Role::Button)
            .aria_label(name.clone())
            .aria_expanded(self.trigger.open)
            .relative()
            .flex()
            .flex_none()
            .h(page::px(24.))
            .w(px(28.))
            .items_center()
            .justify_center()
            .rounded(radius::MD)
            .text_color(look.text_secondary)
            .track_focus(&focus.tab_stop(!self.disabled))
            .when(self.disabled, |button| button.opacity(0.45))
            .when(!self.disabled, |button| button.cursor_pointer().hover(move |style| style.bg(back).text_color(foreground)))
            .child(icon("ellipsis", 16.))
            .children(ring);
        tip(button, name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn choice(value: &str) -> Choice {
        serde_json::from_value(serde_json::json!({ "value": value, "name": value, "description": "" })).unwrap()
    }

    #[test]
    fn a_model_moves_inside_its_own_half_of_the_list() {
        let rows = ["a", "b", "c", "d"].map(choice);
        let favorites = BTreeSet::from(["a".to_string(), "b".into()]);
        assert_eq!(neighbour(&rows, &favorites, "a", true), Some(1));
        assert_eq!(neighbour(&rows, &favorites, "b", true), None);
        assert_eq!(neighbour(&rows, &favorites, "c", false), None);
        assert_eq!(neighbour(&rows, &favorites, "a", false), None);
        assert_eq!(neighbour(&rows, &favorites, "d", true), None);
    }

    #[test]
    fn the_rail_has_each_provider_once_after_the_favorites() {
        assert_eq!(tabs(&["x/a", "y/b", "x/c", "d"].map(choice)), ["", "x", "y", "Models"]);
    }

    #[test]
    fn a_provider_without_a_mark_has_none() {
        assert_eq!((brand_of("claude-work"), brand_of("codex"), brand_of("elsewhere")), (Some("claude"), Some("openai"), None));
    }
}
