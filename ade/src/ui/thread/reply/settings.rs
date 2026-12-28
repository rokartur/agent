//! The settings of a session's agent, of `/settings` (`session-settings.tsx`), with the terminal's five pages and its
//! keys.

use std::collections::HashMap;
use std::rc::Rc;

use ade_host::ipc::SessionReply;
use gpui_kit::component::input as field;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, Entity, FocusHandle, Focusable as _, KeyDownEvent, Render, Role, ScrollHandle, SharedString, Subscription, Window, div, px};
use serde_json::json;

use super::nature::Row;
use super::parts::{Desk, GROUPS, NextGroup, PreviousGroup, Rows, bind_groups, copy, inner, mono, pane, scroll, status};
use super::{Page, nature};
use crate::look::{look, radius, text};
use crate::ui::keys::{self, composing};
use crate::ui::kit::button::{Button, Variant};
use crate::ui::kit::focus_ring;
use crate::ui::kit::input::Input;
use crate::ui::kit::overlay::Reason;
use crate::ui::kit::selectable::selectable;
use crate::ui::thread::controls::plain_button;
use crate::ui::thread::prose::plain;

const TABS: [&str; 5] = ["Status", "Config", "Usage", "Stats", "Skill Profiles"];
const COMMANDS: [&str; 5] = ["/settings --info status", "/settings", "/settings --info day", "/settings --info overview 0", "/settings --profiles"];
const PROFILES: &str = "/settings --profiles";
const ORDER: &str = "/settings --order ";
const CONFIG: usize = 1;
const USAGE: usize = 2;
const STATS: usize = 3;
const SKILLS: usize = 4;
const WIDTH: f32 = 704.;

pub fn ready(command: &str, reply: &SessionReply) -> bool {
    reply.panel.is_none() && command.trim() == "/settings" && COMMANDS.iter().all(|command| *command == "/settings" || reply.choices.iter().any(|choice| choice.command == *command))
}

/// What a row of the skill profiles does: the action, the profile and a skill.
fn profile(row: &Row) -> Option<[String; 3]> {
    serde_json::from_str(row.command.strip_prefix(PROFILES)?.strip_prefix(' ')?).ok()
}

/// What a row of the settings is about: `Theme · dark`.
fn option(row: &Row) -> &str {
    row.command.strip_prefix("/config show ").unwrap_or_else(|| row.label.split(" · ").next().unwrap_or_default())
}

/// Whether Space goes to an option's next value; a model, a context window and a voice are chosen in their own panels.
fn cycles(row: &Row, space: bool) -> bool {
    let own = ["/model", "/context-window", "/voice settings"].contains(&row.command.as_str()) || ["Small model", "Fallback model", "Reviewer model", "Subagent model"].contains(&option(row));
    space && !own || row.label.ends_with(" · on") || row.label.ends_with(" · off")
}

/// The rows for `needle` in the terminal's order: those that hold it, then those that hold its letters in their order.
fn matching(rows: impl Iterator<Item = (Row, String)>, needle: &str) -> Vec<Row> {
    let (needle, mut direct, mut fuzzy) = (needle.to_lowercase(), Vec::new(), Vec::new());
    for (row, words) in rows {
        let words = words.to_lowercase();
        if words.contains(&needle) {
            direct.push(row);
        } else {
            let mut rest = words.as_str();
            let found = needle.chars().filter(|char| !char.is_whitespace()).all(|char| match rest.find(char) {
                Some(at) => {
                    rest = &rest[at + char.len_utf8()..];
                    true
                }
                None => false,
            });
            if found {
                fuzzy.push(row);
            }
        }
    }
    direct.append(&mut fuzzy);
    direct
}

type Then = Box<dyn FnOnce(&mut Settings, &mut Window, &mut Context<Settings>)>;

pub struct Settings {
    desk: Desk,
    page: Rc<SessionReply>,
    tab: usize,
    /// The order of the providers that shows: of the models, or of the web search.
    list: Option<&'static str>,
    /// The profile whose skills show.
    editing: String,
    /// The profile that gets a new name; an empty one is new.
    naming: Option<String>,
    /// The profile that is deleted when D is pressed again.
    confirm: String,
    query: String,
    typing: bool,
    index: usize,
    period: usize,
    models: bool,
    /// The keys go to the choice of a statistic, not to the pages.
    focused: bool,
    message: SharedString,
    loading: bool,
    waited: bool,
    repos: HashMap<String, String>,
    shown: Vec<Row>,
    rows: Rows,
    stood: Option<usize>,
    field: Entity<InputState>,
    name: Entity<InputState>,
    body: FocusHandle,
    summary: (FocusHandle, ScrollHandle),
    _heard: [Subscription; 3],
}

impl Settings {
    pub fn new(desk: Desk, page: Rc<SessionReply>, window: &mut Window, cx: &mut Context<Settings>) -> Settings {
        bind_groups(cx);
        let field = cx.new(|cx| InputState::new(window, cx).placeholder("Filter choices"));
        let name = cx.new(|cx| InputState::new(window, cx));
        let heard = [
            cx.subscribe(&field, |this, field, event: &InputEvent, cx| {
                let value = field.read(cx).value().to_string();
                if matches!(event, InputEvent::Change) && value != this.query {
                    (this.query, this.index, this.typing) = (value, 0, this.typing || this.config());
                    this.lay(cx);
                }
            }),
            cx.subscribe_in(&name, window, |this, _, event: &InputEvent, window, cx| match event {
                InputEvent::PressEnter { .. } => this.save_name(window, cx),
                InputEvent::Change => cx.notify(),
                _ => {}
            }),
            cx.observe_in(&desk.wait, window, |this, _, window, cx| {
                let pending = this.desk.pending(cx);
                if std::mem::replace(&mut this.waited, pending) && !pending {
                    this.settle(window, cx);
                }
                cx.notify();
            }),
        ];
        let mut this = Settings {
            waited: desk.pending(cx),
            desk,
            page,
            tab: CONFIG,
            list: None,
            editing: String::new(),
            naming: None,
            confirm: String::new(),
            query: String::new(),
            typing: false,
            index: 0,
            period: 0,
            models: false,
            focused: false,
            message: SharedString::default(),
            loading: false,
            repos: HashMap::new(),
            shown: Vec::new(),
            rows: Rows::new(0, cx),
            stood: None,
            field,
            name,
            body: cx.focus_handle(),
            summary: (cx.focus_handle(), ScrollHandle::new()),
            _heard: heard,
        };
        this.lay(cx);
        this
    }

    fn config(&self) -> bool {
        self.tab == CONFIG && self.list.is_none()
    }

    fn searching(&self) -> bool {
        self.config() || !self.editing.is_empty()
    }

    fn reports(&self) -> bool {
        !self.config() && self.list.is_none() && self.tab != SKILLS
    }

    fn busy(&self, cx: &App) -> bool {
        self.loading || self.desk.pending(cx)
    }

    fn lay(&mut self, cx: &mut Context<Settings>) {
        let all = nature::rows(&self.page, false);
        self.repos = if self.editing.is_empty() {
            HashMap::new()
        } else {
            all.iter().filter_map(|row| profile(row).filter(|[action, ..]| action == "repo").map(|[.., name]| (name, row.label.clone()))).collect()
        };
        let (config, searching) = (self.config(), self.searching());
        let words = |row: Row| {
            if config {
                let words = row.label.split(" · ").next().unwrap_or_default().to_string();
                return (!COMMANDS.contains(&row.command.as_str())).then_some((row, words));
            }
            let data = profile(&row);
            if self.tab == SKILLS && data.as_ref().is_none_or(|[action, ..]| action == "repo") {
                return None;
            }
            let skill = data.map(|[.., skill]| skill).unwrap_or_default();
            let words = format!("{skill} {}", self.repos.get(&skill).map_or("", String::as_str));
            Some((row, words))
        };
        self.shown = matching(all.into_iter().filter_map(words), if searching { &self.query } else { "" });
        self.rows.reset(self.shown.len(), cx);
        self.stood = None;
        self.reveal();
        cx.notify();
    }

    fn reveal(&self) {
        if self.index < self.shown.len() {
            self.rows.list.scroll_to_reveal_item(self.index);
        }
    }

    fn select(&mut self, index: usize, cx: &mut Context<Settings>) {
        self.index = index.min(self.shown.len().saturating_sub(1));
        self.rows.redraw();
        self.reveal();
        cx.notify();
    }

    /// Empties the filter, or puts `query` into it.
    fn filter(&mut self, query: String, window: &mut Window, cx: &mut Context<Settings>) {
        self.query = query.clone();
        self.field.update(cx, |field, cx| field.set_value(query, window, cx));
    }

    /// Puts the focus where the keys are heard.
    fn settle(&mut self, window: &mut Window, cx: &mut Context<Settings>) {
        let focus = self.first(cx).unwrap_or_else(|| self.body.clone());
        focus.focus(window, cx);
        if self.naming.is_some() {
            self.name.update(cx, |name, cx| name.select_all(window, cx));
        }
    }

    fn load(&mut self, command: impl Into<String>, then: Then, window: &mut Window, cx: &mut Context<Settings>) {
        if self.busy(cx) {
            return;
        }
        (self.loading, self.message) = (true, SharedString::default());
        self.confirm.clear();
        let asked = self.desk.ask(command, cx);
        cx.spawn_in(window, async move |this, cx| {
            let answer = asked.await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.loading = false;
                match answer {
                    Ok(page) => {
                        this.page = Rc::new(page);
                        then(this, window, cx);
                        this.lay(cx);
                    }
                    Err(error) => this.message = error.into(),
                }
                this.settle(window, cx);
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn open(&mut self, tab: usize, window: &mut Window, cx: &mut Context<Settings>) {
        let then: Then = Box::new(move |this, window, cx| {
            (this.tab, this.typing, this.list, this.naming, this.index, this.period, this.models, this.focused) = (tab, false, None, None, 0, 0, false, false);
            this.editing.clear();
            this.filter(String::new(), window, cx);
            this.summary.1.set_offset(Default::default());
        });
        self.load(COMMANDS[tab], then, window, cx);
    }

    fn report(&mut self, period: usize, models: bool, window: &mut Window, cx: &mut Context<Settings>) {
        let what = match (self.tab, models) {
            (USAGE, _) => (if period == 1 { "week" } else { "day" }).to_string(),
            (_, true) => format!("models {period}"),
            (_, false) => format!("overview {period}"),
        };
        let then: Then = Box::new(move |this, _, _| {
            (this.period, this.models) = (period, models);
            this.summary.1.set_offset(Default::default());
        });
        self.load(format!("/settings --info {what}"), then, window, cx);
    }

    fn profile(&mut self, action: &'static str, owner: String, value: String, window: &mut Window, cx: &mut Context<Settings>) {
        let command = if action == "back" { PROFILES.to_string() } else { format!("{PROFILES} {}", json!([action, owner, value])) };
        let then: Then = Box::new(move |this, window, cx| {
            this.naming = None;
            if ["open", "skill", "repo"].contains(&action) {
                this.editing = owner;
                if action == "open" {
                    this.index = 0;
                    this.filter(String::new(), window, cx);
                }
                return;
            }
            this.editing.clear();
            let target = if ["create", "rename"].contains(&action) { value.split_whitespace().collect::<Vec<_>>().join("-") } else { owner };
            let at = this.page.choices.iter().position(|choice| {
                let row = Row { label: String::new(), detail: String::new(), command: choice.command.clone(), remove: None };
                super::settings::profile(&row).is_some_and(|[_, owner, _]| owner == target)
            });
            this.index = at.unwrap_or_else(|| this.index.min(this.page.choices.len().saturating_sub(1)));
            this.filter(String::new(), window, cx);
        });
        self.load(command, then, window, cx);
    }

    /// The order of the providers of `list`, after one has moved in it.
    fn providers(&mut self, list: &'static str, moved: Option<(&str, String)>, window: &mut Window, cx: &mut Context<Settings>) {
        let command = format!("{ORDER}{list}{}", moved.as_ref().map(|(way, provider)| format!(" {way} {provider}")).unwrap_or_default());
        let provider = moved.map(|(_, provider)| provider);
        let then: Then = Box::new(move |this, window, cx| {
            this.list = Some(list);
            this.index = this.page.choices.iter().position(|choice| Some(&choice.label) == provider.as_ref()).unwrap_or(0);
            this.filter(String::new(), window, cx);
        });
        self.load(command, then, window, cx);
    }

    fn back(&mut self, window: &mut Window, cx: &mut Context<Settings>) {
        if self.busy(cx) {
            return;
        }
        if self.naming.take().is_some() {
            self.settle(window, cx);
        } else if !self.editing.is_empty() {
            self.profile("back", self.editing.clone(), String::new(), window, cx);
        } else if self.list.is_some() {
            let then: Then = Box::new(|this, _, _| {
                this.list = None;
                let order = format!("{ORDER}models");
                let own = this.page.choices.iter().filter(|choice| !COMMANDS.contains(&choice.command.as_str()));
                this.index = own.map(|choice| &choice.command).position(|command| *command == order).unwrap_or(0);
            });
            self.load("/settings", then, window, cx);
        } else if !self.query.is_empty() {
            (self.typing, self.index) = (false, 0);
            self.filter(String::new(), window, cx);
            self.lay(cx);
        } else {
            self.desk.close(window, cx);
        }
        cx.notify();
    }

    fn rename(&mut self, owner: String, window: &mut Window, cx: &mut Context<Settings>) {
        self.confirm.clear();
        self.name.update(cx, |name, cx| name.set_value(owner.clone(), window, cx));
        self.naming = Some(owner);
        self.settle(window, cx);
        cx.notify();
    }

    fn save_name(&mut self, window: &mut Window, cx: &mut Context<Settings>) {
        let name = self.name.read(cx).value().to_string();
        if let Some(owner) = self.naming.clone().filter(|_| !name.trim().is_empty()) {
            self.profile(if owner.is_empty() { "create" } else { "rename" }, owner, name, window, cx);
        }
    }

    fn choose(&mut self, at: usize, space: bool, window: &mut Window, cx: &mut Context<Settings>) {
        let Some(row) = self.shown.get(at).cloned() else { return };
        if self.config() {
            if row.command == format!("{ORDER}models") && !space {
                self.providers("models", None, window, cx);
            } else if cycles(&row, space) {
                self.load(format!("/settings --cycle {}", option(&row)), Box::new(|_, _, _| {}), window, cx);
            } else {
                self.desk.run(row.command, window, cx);
            }
            return;
        }
        let Some([action, owner, skill]) = profile(&row) else { return };
        match action.as_str() {
            "create" if !space => self.rename(String::new(), window, cx),
            "open" => self.profile(if space { "toggle" } else { "open" }, owner, String::new(), window, cx),
            "skill" if space => self.profile("skill", owner, skill, window, cx),
            "skill" if self.repos.contains_key(&skill) => self.profile("repo", owner, skill, window, cx),
            _ => {}
        }
    }

    /// Whether the panel takes a key; `named` ones come from the field's own actions too, which are heard before it.
    fn take_key(&mut self, key: &str, shift: bool, held: bool, char: Option<&str>, window: &mut Window, cx: &mut Context<Settings>) -> bool {
        if self.busy(cx) {
            return true;
        }
        if self.naming.is_some() {
            return false;
        }
        let in_field = self.field.focus_handle(cx).is_focused(window);
        let on_row = self.rows.at(window);
        // On one of the buttons Enter and Space press it.
        if ["enter", "space"].contains(&key) && !in_field && on_row.is_none() && !self.body.is_focused(window) && !self.summary.0.is_focused(window) {
            return false;
        }
        let confirm = if held { self.confirm.clone() } else { std::mem::take(&mut self.confirm) };
        cx.notify();
        let (up, down, left) = (key == "up", key == "down", key == "left");
        if key == "tab"
            && let Some(list) = self.list
        {
            self.providers(if list == "models" { "web" } else { "models" }, None, window, cx);
            return true;
        }
        if self.list.is_none() && self.editing.is_empty() && (key == "tab" || (left || key == "right") && !self.typing) {
            if self.focused && key != "tab" {
                self.report(self.period, !self.models, window, cx);
            } else {
                let step = if left || shift && key == "tab" { TABS.len() - 1 } else { 1 };
                self.open((self.tab + step) % TABS.len(), window, cx);
            }
            return true;
        }
        if self.reports() {
            let pane = &self.summary.1;
            match key {
                "d" | "w" if self.tab == USAGE => self.report(usize::from(key == "w"), false, window, cx),
                "r" if self.tab == STATS => self.report((self.period + 1) % 3, self.models, window, cx),
                "down" if self.tab == STATS && !self.focused => self.focused = true,
                "up" if self.focused && pane.offset().y >= px(0.) => self.focused = false,
                "up" | "down" => drop(scroll(pane, if up { -20. } else { 20. })),
                "pageup" | "pagedown" => {
                    let page = (f32::from(pane.bounds().size.height) - 20.).max(20.);
                    scroll(pane, if key == "pageup" { -page } else { page });
                }
                _ => return false,
            }
            return true;
        }
        let last = self.shown.len().saturating_sub(1);
        if ["up", "down", "pageup", "pagedown", "home", "end"].contains(&key) {
            if let Some(list) = self.list
                && shift
                && (up || down)
                && let Some(row) = self.shown.get(self.index)
            {
                let provider = row.label.clone();
                self.providers(list, Some((if up { "up" } else { "down" }, provider)), window, cx);
                return true;
            }
            if self.config() && std::mem::take(&mut self.typing) && down {
                return true;
            }
            let page = ((f32::from(self.rows.list.viewport_bounds().size.height) / 40.).floor() as usize).max(1);
            let to = match key {
                "home" => 0,
                "end" => last,
                "up" => self.index.saturating_sub(1),
                "pageup" => self.index.saturating_sub(page),
                "pagedown" => self.index + page,
                _ => self.index + 1,
            };
            self.select(to, cx);
            return true;
        }
        if self.config() && key == "/" && !self.typing {
            self.typing = true;
            self.field.focus_handle(cx).focus(window, cx);
            return true;
        }
        if self.list.is_none() && self.index < self.shown.len() && ["enter", "space"].contains(&key) && !(self.config() && self.typing && key == "space") {
            if !held {
                self.choose(self.index, key == "space", window, cx);
            }
            return true;
        }
        if self.tab == SKILLS && self.editing.is_empty() && ["r", "d"].contains(&key) {
            let Some(owner) = self.owner().filter(|_| !held) else { return true };
            if key == "r" {
                self.rename(owner, window, cx);
            } else if confirm == owner {
                self.profile("delete", owner, String::new(), window, cx);
            } else {
                self.confirm = owner;
            }
            return true;
        }
        if let Some(char) = char.filter(|char| self.searching() && !in_field && char.chars().count() == 1) {
            self.typing |= self.config();
            self.index = 0;
            self.filter(format!("{}{char}", self.query), window, cx);
            self.lay(cx);
            self.field.focus_handle(cx).focus(window, cx);
            return true;
        }
        false
    }

    /// The profile of the marked row.
    fn owner(&self) -> Option<String> {
        profile(self.shown.get(self.index)?).map(|[_, owner, _]| owner).filter(|owner| !owner.is_empty())
    }

    fn take_action(&mut self, key: &str, window: &mut Window, cx: &mut Context<Settings>) {
        if self.take_key(key, false, keys::held(cx), None, window, cx) {
            cx.stop_propagation();
        }
    }

    /// ⌘← and ^A are the field's own way to its start, which its action does not tell from Home.
    fn take_edge(&mut self, key: &str, window: &mut Window, cx: &mut Context<Settings>) {
        if !window.modifiers().modified() {
            self.take_action(key, window, cx);
        }
    }

    fn copy(&mut self, cx: &mut Context<Settings>) {
        copy(self.page.text.clone(), cx);
        self.message = "Copied to clipboard.".into();
        cx.notify();
    }

    fn draw(&self, at: usize, busy: bool, cx: &mut Context<Settings>) -> AnyElement {
        let (Some(row), Some(focus)) = (self.shown.get(at), self.rows.handle(at)) else { return div().into_any_element() };
        let look = look(cx);
        let (lit, muted, chosen) = (look.accent, look.text_muted, at == self.index);
        let repo = profile(row).and_then(|[.., skill]| self.repos.get(&skill).cloned());
        text(plain_button(("setting", at), row.label.clone()), if chosen { 600 } else { 400 }, 14., 20.)
            .data("row-index", at.to_string())
            .data("aria-current", chosen)
            .track_focus(&focus)
            .disabled(busy)
            .flex()
            .items_center()
            .justify_between()
            .w_full()
            .h(px(40.))
            .rounded(radius::MD)
            .px(px(12.))
            .cursor_pointer()
            .hover(move |row| row.bg(lit))
            .when(chosen, |row| row.bg(lit))
            .on_click(cx.listener(move |this, _, window, cx| {
                this.index = at;
                this.rows.redraw();
                if this.list.is_none() {
                    this.choose(at, !this.editing.is_empty(), window, cx);
                }
                cx.notify();
            }))
            .child(div().min_w_0().truncate().child(row.label.clone()))
            .children(repo.map(|repo| div().flex_none().text_color(muted).child(repo)))
            .into_any_element()
    }

    fn naming(&self, owner: &str, busy: bool, cx: &mut Context<Settings>) -> AnyElement {
        let save = Button::new("save").label("Save").disabled(busy || self.name.read(cx).value().trim().is_empty()).on_click(cx.listener(|this, _, window, cx| this.save_name(window, cx)));
        let cancel = Button::new("cancel").variant(Variant::Secondary).label("Cancel").on_click(cx.listener(|this, _, window, cx| this.back(window, cx)));
        div().id(SharedString::from(format!("naming {owner}"))).flex().gap(px(8.)).child(Input::new(&self.name, "Profile name").labelled()).child(save).child(cancel).into_any_element()
    }

    /// The pages, or the two orders of providers.
    fn tabs(&self, busy: bool, cx: &mut Context<Settings>) -> impl IntoElement + use<> {
        let accent = look(cx).accent;
        let names: &[&str] = if self.list.is_some() { &["Models", "Web search"] } else { &TABS };
        let chosen = self.list.map_or(self.tab, |list| usize::from(list == "web"));
        let tabs: Vec<_> = names
            .iter()
            .enumerate()
            .map(|(at, name)| {
                let click = cx.listener(
                    move |this: &mut Settings, _, window: &mut Window, cx: &mut Context<Settings>| {
                        if this.list.is_some() { this.providers(if at == 1 { "web" } else { "models" }, None, window, cx) } else { this.open(at, window, cx) }
                    },
                );
                let button =
                    Button::new(("tab", at)).variant(Variant::Secondary).label(*name).disabled(busy).on_click(click).when(at == chosen, |tab| tab.bg(accent).font_weight(gpui_kit::FontWeight::BOLD));
                div().id(("tab-of", at)).role(Role::Tab).aria_label(*name).aria_selected(at == chosen).child(button)
            })
            .collect();
        div().id("tabs").role(Role::TabList).flex().flex_wrap().gap(px(4.)).children(tabs)
    }

    fn summary(&self, window: &Window, cx: &mut Context<Settings>) -> impl IntoElement + use<> {
        let button = |id: &'static str, label: &'static str, cx: &mut Context<Settings>, click: fn(&mut Settings, &mut Window, &mut Context<Settings>)| {
            Button::new(id).variant(Variant::Secondary).label(label).on_click(cx.listener(move |this, _, window, cx| click(this, window, cx)))
        };
        let choices = match self.tab {
            USAGE => Some(
                div()
                    .flex()
                    .gap(px(4.))
                    .child(button("day", "Day", cx, |this, window, cx| this.report(0, false, window, cx)))
                    .child(button("week", "Week", cx, |this, window, cx| this.report(1, false, window, cx))),
            ),
            STATS => {
                let period = ["All time", "Last 7 days", "Last 30 days"][self.period];
                let ring = self.focused.then(|| focus_ring(radius::MD, 0., 1., cx));
                Some(
                    div()
                        .relative()
                        .flex()
                        .gap(px(4.))
                        .rounded(radius::MD)
                        .child(button("period", period, cx, |this, window, cx| this.report((this.period + 1) % 3, this.models, window, cx)))
                        .child(button("overview", "Overview", cx, |this, window, cx| this.report(this.period, false, window, cx)).pressed(!self.models))
                        .child(button("by-model", "Models", cx, |this, window, cx| this.report(this.period, true, window, cx)).pressed(self.models))
                        .children(ring),
                )
            }
            _ => None,
        };
        let words = pane("summary", true, &self.summary.0, &self.summary.1, window, cx, mono(cx).whitespace_nowrap().child(selectable("summary-text", plain(self.page.text.clone()))))
            .max_h(window.viewport_size().height * 0.48);
        div().flex().flex_col().min_h_0().gap(px(8.)).children(choices).child(words).child(button("copy", "Copy · Ctrl+S", cx, |this, _, cx| this.copy(cx)))
    }
}

impl Page for Settings {
    const WIDTH: f32 = WIDTH;

    fn title(&self) -> SharedString {
        "/settings".into()
    }

    fn description(&self) -> Option<SharedString> {
        Some(match (&self.naming, self.list) {
            (_, Some(_)) => "Provider order".into(),
            (Some(owner), _) if owner.is_empty() => "New skill profile".into(),
            (Some(owner), _) => format!("Rename {owner}").into(),
            _ if !self.editing.is_empty() => format!("Skills in {}", self.editing).into(),
            _ => TABS[self.tab].into(),
        })
    }

    fn first(&self, cx: &App) -> Option<FocusHandle> {
        Some(if self.naming.is_some() {
            self.name.focus_handle(cx)
        } else if self.searching() {
            self.field.focus_handle(cx)
        } else {
            self.body.clone()
        })
    }

    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Settings>) -> bool {
        let (stroke, held) = (&event.keystroke, event.is_held);
        if stroke.modifiers.platform || stroke.modifiers.alt || composing(stroke) || stroke.key == "escape" {
            return false;
        }
        if stroke.modifiers.control {
            let copies = stroke.key == "s" && self.reports();
            if copies {
                self.copy(cx);
            }
            return copies;
        }
        self.take_key(&stroke.key, stroke.modifiers.shift, held, stroke.key_char.as_deref(), window, cx)
    }

    fn ask(&mut self, _: Reason, window: &mut Window, cx: &mut Context<Settings>) -> bool {
        self.back(window, cx);
        false
    }
}

impl Render for Settings {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Settings>) -> impl IntoElement {
        let stands = self.rows.at(window);
        if std::mem::replace(&mut self.stood, stands) != stands
            && let Some(at) = stands
        {
            (self.index, self.typing) = (at, false);
        }
        let (busy, high) = (self.busy(cx), window.viewport_size().height);
        let column = div()
            .id("settings")
            .data("aria-busy", busy)
            .track_focus(&self.body)
            .key_context(GROUPS)
            .flex()
            .flex_col()
            .gap(px(8.))
            .max_h(high * 0.72)
            .on_action(cx.listener(|this, _: &NextGroup, window, cx| {
                if !this.take_key("tab", false, false, None, window, cx) {
                    cx.propagate();
                }
            }))
            .on_action(cx.listener(|this, _: &PreviousGroup, window, cx| {
                if !this.take_key("tab", true, false, None, window, cx) {
                    cx.propagate();
                }
            }))
            .capture_action(cx.listener(|this, _: &field::MoveUp, window, cx| this.take_action("up", window, cx)))
            .capture_action(cx.listener(|this, _: &field::MoveDown, window, cx| this.take_action("down", window, cx)))
            .capture_action(cx.listener(|this, _: &field::MoveLeft, window, cx| this.take_action("left", window, cx)))
            .capture_action(cx.listener(|this, _: &field::MoveRight, window, cx| this.take_action("right", window, cx)))
            .capture_action(cx.listener(|this, _: &field::MovePageUp, window, cx| this.take_action("pageup", window, cx)))
            .capture_action(cx.listener(|this, _: &field::MovePageDown, window, cx| this.take_action("pagedown", window, cx)))
            .capture_action(cx.listener(|this, _: &field::MoveHome, window, cx| this.take_edge("home", window, cx)))
            .capture_action(cx.listener(|this, _: &field::MoveEnd, window, cx| this.take_edge("end", window, cx)))
            .capture_action(cx.listener(|this, _: &field::Enter, window, cx| this.take_action("enter", window, cx)));
        let column = match self.naming.clone() {
            Some(owner) => column.child(self.naming(&owner, busy, cx)),
            None => {
                let editing = !self.editing.is_empty();
                let tabs = (!editing).then(|| self.tabs(busy, cx));
                let filter = if editing { "Filter skills" } else { "Filter choices" };
                self.field.update(cx, |field, cx| {
                    if field.presentation().placeholder().as_ref() != filter {
                        field.set_placeholder(filter, window, cx);
                    }
                });
                let search = self.searching().then(|| {
                    let clicked = cx.listener(|this: &mut Settings, _: &gpui_kit::MouseDownEvent, _, _| this.typing |= this.config());
                    div().id("filter").capture_any_mouse_down(clicked).child(Input::new(&self.field, filter).labelled())
                });
                let content = if self.reports() {
                    self.summary(window, cx).into_any_element()
                } else {
                    let draw = cx.processor(move |this: &mut Settings, at: usize, _, cx| this.draw(at, busy, cx));
                    let rows =
                        self.rows.draw("rows", "Settings", 0., high * 0.42, inner(WIDTH, window), draw).flex_shrink(1.).h(high * 0.42).when(self.shown.is_empty(), |rows| rows.child("No matches."));
                    let help: Option<SharedString> = if self.list.is_some() {
                        Some("Shift + ↑ / ↓ to move · Tab to switch lists".into())
                    } else if editing {
                        Some("Space toggles a skill · Enter toggles its repository".into())
                    } else if self.tab == SKILLS && self.owner().is_some() {
                        Some(if self.confirm.is_empty() { "Space toggles the profile · R renames · D deletes".into() } else { format!("Press D again to delete {}", self.confirm).into() })
                    } else {
                        None
                    };
                    div().flex().flex_col().min_h_0().gap(px(8.)).child(rows).children(help).into_any_element()
                };
                let back = Button::new("back")
                    .variant(Variant::Secondary)
                    .label(if self.list.is_some() || editing { "Back" } else { "Done" })
                    .on_click(cx.listener(|this, _, window, cx| this.back(window, cx)));
                column.children(tabs).children(search).child(content).child(back)
            }
        };
        let says = Some(self.desk.error(cx)).filter(|error| !error.is_empty()).unwrap_or_else(|| self.message.clone());
        column.when(!says.is_empty(), |column| column.child(status("says", says)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(label: &str, command: &str) -> Row {
        Row { label: label.into(), detail: String::new(), command: command.into(), remove: None }
    }

    #[test]
    fn what_holds_the_words_comes_before_what_holds_their_letters() {
        let rows = ["The mode", "Theme", "Font"].map(|label| (row(label, label), label.to_string()));
        assert_eq!(matching(rows.into_iter(), "THEME").into_iter().map(|row| row.label).collect::<Vec<_>>(), ["Theme", "The mode"]);
        let rows = ["a", "b"].map(|label| (row(label, label), label.to_string()));
        assert_eq!(matching(rows.into_iter(), "").len(), 2);
    }

    #[test]
    fn space_goes_through_values_and_enter_only_switches() {
        let theme = row("Theme · dark", "/config show Theme");
        assert_eq!((cycles(&theme, true), cycles(&theme, false)), (true, false));
        let sound = row("Sound · on", "/config show Sound");
        assert!(cycles(&sound, false));
        assert_eq!(option(&sound), "Sound");
        assert!(!cycles(&row("Model · opus", "/model"), true));
        assert!(!cycles(&row("Small model · haiku", "/config show Small model"), true));
    }

    #[test]
    fn a_profiles_row_says_what_it_acts_on() {
        assert_eq!(profile(&row("", r#"/settings --profiles ["open","work",""]"#)), Some(["open".into(), "work".into(), String::new()]));
        assert_eq!(profile(&row("", "/settings --profiles")), None);
        assert_eq!(profile(&row("", r#"/settings --profiles ["open"]"#)), None);
    }
}
