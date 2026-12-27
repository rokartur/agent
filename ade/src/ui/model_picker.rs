//! The model menu as T3 Code lays it out: a star for the favorites and the agents in a rail, the models of one under a
//! search with `cmd-1` to `cmd-9`, the efforts beside them, and under them a row with the speed, the agent's switches
//! and the mode. Picking another agent's model switches the session's agent, which ADE allows until the first prompt.

use std::cell::RefCell;
use std::rc::Rc;

use gpui_kit::base::{Disableable as _, TestSupportExt as _};
use gpui_kit::component::button::{Button, ButtonGroup, ButtonVariants as _};
use gpui_kit::component::input::{Enter, InputEvent, InputState, MoveDown, MoveUp};
use gpui_kit::component::kbd::Kbd;
use gpui_kit::component::menu::{ContextMenuExt as _, PopupMenuItem};
use gpui_kit::component::popover::Popover;
use gpui_kit::component::{ActiveTheme as _, Icon, IconName, Selectable as _, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::event::{Choice, ConfigOption};
use crate::store::Store;
use crate::ui::composer::{mode_text, model_mark};
use crate::ui::{self, BAR, CONTROL, MENU_ROW, TEXT};

/// The categories this menu sets.
pub const CATEGORIES: [&str; 4] = ["model", "thought_level", "mode", "speed"];
/// The rail entry that holds the agents running in their own TUI, which list no models.
const TERMINAL: &str = "terminal";
/// The rail entry that lists the favorite models of every agent.
const FAVORITES: &str = "favorites";
/// Anthropic's orange, in which T3 Code draws Claude's mark.
const CLAUDE_ORANGE: u32 = 0xD97757;

/// Whether the menu sets `option`: its categories, and the agent's on/off switches such as Claude Code's ultracode.
pub fn holds(option: &ConfigOption) -> bool {
    CATEGORIES.contains(&option.category.as_str()) || is_switch(option)
}

/// An option with only the choices `on` and `off`, outside the categories the menu lays out on its own.
fn is_switch(option: &ConfigOption) -> bool {
    let mut values: Vec<&str> = option.choices.iter().map(|choice| choice.value.as_str()).collect();
    values.sort_unstable();
    !CATEGORIES.contains(&option.category.as_str()) && values == ["off", "on"]
}

/// An agent the menu offers: its name, its mark and the command line that starts it.
#[derive(Clone, Debug, PartialEq)]
pub struct Harness {
    pub name: &'static str,
    pub mark: &'static str,
    pub command: Vec<String>,
}

pub struct ModelPicker {
    options: Vec<ConfigOption>,
    harnesses: Vec<Harness>,
    /// Holds `favorite_models`, a device setting.
    store: Rc<RefCell<Store>>,
    /// `favorite_models` as read when the menu opened or a star changed it.
    favorites: Vec<String>,
    /// The session's agent, its folder, and whether it got a prompt: after one, its agent stays.
    command: Vec<String>,
    cwd: String,
    prompted: bool,
    /// The computer `agent serve` runs the session on, kept out of `command` so the agent's rows still match it.
    host: Option<String>,
    /// The other computers the session may run on, each with whether it is online, read when the menu opens.
    hosts: Vec<(String, bool)>,
    /// The models of the other agents shown since the menu opened, each read from a start of that agent.
    listed: Vec<(String, Listed)>,
    search: Entity<InputState>,
    open: bool,
    modes_open: bool,
    /// The rail entry whose rows show while the search is empty: an agent's command line, `TERMINAL` or `FAVORITES`.
    shown: String,
    /// The row Enter picks.
    highlighted: usize,
    _search: Subscription,
}

enum Listed {
    Loading,
    Models(Vec<Choice>),
    Failed(String),
}

/// One row of the list: a model of the agent `command`, or with an empty `value` a terminal agent itself.
#[derive(Clone, Debug, PartialEq)]
struct Row {
    command: Vec<String>,
    value: String,
    name: String,
    mark: Option<&'static str>,
    /// The name of the row's agent in the menu, which keys its favorite.
    agent: Option<&'static str>,
    /// A favorite of an agent whose models are not listed yet, named by its id: shown only in the favorites.
    guessed: bool,
}

impl Row {
    /// The rail entry the row is under.
    fn entry(&self) -> String {
        entry(&self.command)
    }

    /// The row's entry in `favorite_models`; a terminal agent and a model of an agent the menu does not offer have none.
    fn favorite(&self) -> Option<String> {
        let agent = self.agent?;
        (!self.value.is_empty()).then(|| format!("{agent}/{}", self.value))
    }
}

/// A choice made in the menu: set `option` to `value`.
pub struct Picked {
    pub option: ConfigOption,
    pub value: String,
}

/// Another agent picked in the menu: the session runs `command` in place of its own, on `model` when given.
pub struct SwitchAgent {
    pub command: Vec<String>,
    pub model: Option<String>,
}

impl EventEmitter<Picked> for ModelPicker {}
impl EventEmitter<SwitchAgent> for ModelPicker {}

impl ModelPicker {
    pub fn new(harnesses: Vec<Harness>, store: Rc<RefCell<Store>>, window: &mut Window, cx: &mut Context<ModelPicker>) -> ModelPicker {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("Search models..."));
        let subscription = cx.subscribe(&search, |this, _, event: &InputEvent, cx| {
            if let InputEvent::Change = event {
                this.highlighted = 0;
                cx.notify();
            }
        });
        ModelPicker {
            options: Vec::new(),
            harnesses,
            store,
            favorites: Vec::new(),
            command: Vec::new(),
            cwd: String::new(),
            prompted: false,
            host: None,
            hosts: Vec::new(),
            listed: Vec::new(),
            search,
            open: false,
            modes_open: false,
            shown: String::new(),
            highlighted: 0,
            _search: subscription,
        }
    }

    pub fn set_options(&mut self, options: Vec<ConfigOption>, cx: &mut Context<ModelPicker>) {
        if self.options != options {
            self.options = options;
            cx.notify();
        }
    }

    /// The session's agent, folder and whether it got its first prompt.
    pub fn set_session(&mut self, command: Vec<String>, cwd: String, prompted: bool, cx: &mut Context<ModelPicker>) {
        let host = crate::agents::attach::host(&command).map(String::from);
        let command = crate::agents::attach::on_host(&command, None);
        if (&self.command, &self.cwd, self.prompted, &self.host) != (&command, &cwd, prompted, &host) {
            (self.command, self.cwd, self.prompted, self.host) = (command, cwd, prompted, host);
            cx.notify();
        }
    }

    pub fn show(&mut self, window: &mut Window, cx: &mut Context<ModelPicker>) {
        self.set_open(true, window, cx);
    }

    fn set_open(&mut self, open: bool, window: &mut Window, cx: &mut Context<ModelPicker>) {
        self.open = open;
        self.modes_open = false;
        self.listed.clear();
        if open {
            self.favorites = self.store.borrow().settings(None).favorite_models;
            self.shown = entry(&self.command);
            self.highlighted = 0;
            self.search.update(cx, |search, cx| search.set_value("", window, cx));
            self.list_hosts(cx);
        }
        cx.notify();
    }

    /// Reads the computers an `agent serve` session may run on, off the main thread: `tailscale status` takes a moment.
    fn list_hosts(&mut self, cx: &mut Context<ModelPicker>) {
        if !crate::agents::attaches(&self.command) {
            return;
        }
        let program = self.command[0].clone();
        cx.spawn(async move |this, cx| {
            let hosts = cx.background_spawn(async move { crate::agents::attach::hosts(&program) }).await;
            let _ = this.update(cx, |this, cx| {
                this.hosts = hosts;
                cx.notify();
            });
        })
        .detach();
    }

    /// Moves the session's server to `host`, or back here with none; only before the first prompt, as `/move` moves a
    /// thread that has one.
    fn pick_host(&mut self, host: Option<String>, window: &mut Window, cx: &mut Context<ModelPicker>) {
        if host != self.host {
            cx.emit(SwitchAgent { command: crate::agents::attach::on_host(&self.command, host.as_deref()), model: None });
        }
        self.set_open(false, window, cx);
    }

    fn option(&self, category: &str) -> Option<&ConfigOption> {
        self.options.iter().find(|option| option.category == category)
    }

    /// The session's agent may become `command`: always before the first prompt, after it as a handoff (mechanic 16)
    /// between two ACP agents, since a terminal agent takes no history.
    fn can_switch_to(&self, command: &[String]) -> bool {
        !self.prompted || command == self.command || !is_terminal(command) && !is_terminal(&self.command)
    }

    fn harness(&self, command: &[String]) -> Option<&Harness> {
        self.harnesses.iter().find(|harness| harness.command == command)
    }

    /// Whether the menu knows the models of the agent `command`: it runs and lists them, or a start listed them.
    fn knows_models(&self, command: &[String]) -> bool {
        if command == self.command {
            return self.option("model").is_some();
        }
        let key = command.join(" ");
        self.listed.iter().any(|(listed, models)| *listed == key && matches!(models, Listed::Models(_)))
    }

    /// Every row the menu knows: the session agent's models, the models listed of the others, the terminal agents, and
    /// the favorites of agents whose models are not listed.
    fn all_rows(&self) -> Vec<Row> {
        let mut rows = Vec::new();
        let own = self.harness(&self.command).map(|harness| harness.name);
        for choice in self.option("model").into_iter().flat_map(|model| &model.choices) {
            rows.push(Row { command: self.command.clone(), value: choice.value.clone(), name: choice.name.clone(), mark: mark(choice), agent: own, guessed: false });
        }
        for (listed, models) in &self.listed {
            let (Some(harness), Listed::Models(models)) = (self.harnesses.iter().find(|harness| harness.command.join(" ") == *listed), models) else { continue };
            for choice in models {
                rows.push(Row { command: harness.command.clone(), value: choice.value.clone(), name: choice.name.clone(), mark: mark(choice), agent: Some(harness.name), guessed: false });
            }
        }
        for harness in self.harnesses.iter().filter(|harness| is_terminal(&harness.command)) {
            rows.push(Row { command: harness.command.clone(), value: String::new(), name: harness.name.into(), mark: Some(harness.mark), agent: Some(harness.name), guessed: false });
        }
        for favorite in &self.favorites {
            let Some((agent, value)) = favorite.split_once('/') else { continue };
            let Some(harness) = self.harnesses.iter().find(|harness| harness.name == agent) else { continue };
            if !self.knows_models(&harness.command) {
                rows.push(Row { command: harness.command.clone(), value: value.into(), name: value.into(), mark: model_mark(value, value), agent: Some(harness.name), guessed: true });
            }
        }
        rows.retain(|row| self.can_switch_to(&row.command));
        rows
    }

    fn rows(&self, cx: &App) -> Vec<Row> {
        visible(self.all_rows(), &self.shown, &self.search.read(cx).value(), &self.favorites)
    }

    /// Picks a model of the session's agent; another agent's row switches the session to that agent.
    fn pick_row(&mut self, row: Row, window: &mut Window, cx: &mut Context<ModelPicker>) {
        if row.command != self.command {
            let model = Some(row.value).filter(|value| !value.is_empty());
            cx.emit(SwitchAgent { command: row.command, model });
            return self.set_open(false, window, cx);
        }
        if row.value.is_empty() {
            return self.set_open(false, window, cx);
        }
        self.pick("model", row.value, window, cx);
    }

    fn pick(&mut self, category: &str, value: String, window: &mut Window, cx: &mut Context<ModelPicker>) {
        let Some(option) = self.option(category).cloned() else { return };
        cx.emit(Picked { option, value });
        match category {
            "model" => self.set_open(false, window, cx),
            "mode" => self.modes_open = false,
            _ => {}
        }
        cx.notify();
    }

    fn pick_model(&mut self, row: usize, window: &mut Window, cx: &mut Context<ModelPicker>) {
        if let Some(row) = self.rows(cx).into_iter().nth(row) {
            self.pick_row(row, window, cx);
        }
    }

    /// Stars the model `favorite` in this device's `settings.json`, or unstars it.
    fn toggle_favorite(&mut self, favorite: &str, cx: &mut Context<ModelPicker>) {
        let mut store = self.store.borrow_mut();
        let changed = store.change_settings(None, |settings| match settings.favorite_models.iter().position(|starred| starred == favorite) {
            Some(at) => drop(settings.favorite_models.remove(at)),
            None => settings.favorite_models.push(favorite.to_string()),
        });
        if let Err(error) = changed {
            eprintln!("ade: {error}");
        }
        self.favorites = store.settings(None).favorite_models;
        cx.notify();
    }

    fn toggle_highlighted_favorite(&mut self, cx: &mut Context<ModelPicker>) {
        if let Some(favorite) = self.rows(cx).into_iter().nth(self.highlighted).and_then(|row| row.favorite()) {
            self.toggle_favorite(&favorite, cx);
        }
    }

    /// Shows the rows of rail entry `shown`; the favorites start each agent they name, so their models get names.
    fn show_entry(&mut self, shown: String, window: &mut Window, cx: &mut Context<ModelPicker>) {
        self.shown = shown.clone();
        self.highlighted = 0;
        self.search.update(cx, |search, cx| search.set_value("", window, cx));
        cx.notify();
        let commands: Vec<Vec<String>> = if shown == FAVORITES {
            let agents: Vec<&str> = self.favorites.iter().filter_map(|favorite| favorite.split_once('/')).map(|(agent, _)| agent).collect();
            self.harnesses.iter().filter(|harness| agents.contains(&harness.name) && self.can_switch_to(&harness.command)).map(|harness| harness.command.clone()).collect()
        } else {
            self.harnesses.iter().filter(|harness| harness.command.join(" ") == shown).map(|harness| harness.command.clone()).collect()
        };
        for command in commands {
            self.list_models(command, cx);
        }
    }

    /// Lists the models of the agent `command` from a start of it in the session's folder, which closes once it lists
    /// them: ADE knows an agent's models only from the agent.
    fn list_models(&mut self, command: Vec<String>, cx: &mut Context<ModelPicker>) {
        let key = command.join(" ");
        if command == self.command || is_terminal(&command) || self.listed.iter().any(|(listed, _)| *listed == key) {
            return;
        }
        self.listed.push((key.clone(), Listed::Loading));
        let cwd = self.cwd.clone();
        let store = self.store.borrow();
        let (command, launch) = crate::agents::launch(&store.settings(None), &command, None, &store.accounts());
        drop(store);
        cx.spawn(async move |this, cx| {
            let listed = match crate::agents::models(&command, &launch, &cwd).await {
                Ok(models) => Listed::Models(models),
                Err(error) => Listed::Failed(error),
            };
            let _ = this.update(cx, |this, cx| {
                // Gone when the menu closed meanwhile.
                if let Some((_, slot)) = this.listed.iter_mut().find(|(listed, _)| *listed == key) {
                    *slot = listed;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// The trigger's text, as T3 Code's "Opus 5.5 medium"; the agent's name while it lists no model.
    fn label(&self) -> String {
        let model = self.option("model").map(|model| short_name(current_name(model)));
        let effort = self.option("thought_level").map(current_name);
        let label = match (model, effort) {
            (Some(model), Some(effort)) => format!("{model} {effort}"),
            (Some(model), None) => model.to_string(),
            _ => self.harness(&self.command).map_or("Agent", |harness| harness.name).to_string(),
        };
        match &self.host {
            Some(host) => format!("{label} · {host}"),
            None => label,
        }
    }

    /// What the list says in place of rows: no favorites, the shown agent is starting, failed, or lists nothing.
    fn empty_line(&self, cx: &App) -> String {
        let searching = !self.search.read(cx).value().is_empty();
        if self.shown == FAVORITES && !searching {
            return if self.favorites.is_empty() { "No favorites yet".into() } else { "No favorite of this session's agent".into() };
        }
        let name = self.harnesses.iter().find(|harness| harness.command.join(" ") == self.shown).map_or("The agent", |harness| harness.name);
        match self.listed.iter().find(|(listed, _)| *listed == self.shown).map(|(_, listed)| listed) {
            Some(Listed::Loading) => format!("Starting {name} to list its models"),
            Some(Listed::Failed(error)) => format!("{name} did not start: {error}"),
            _ if searching => "No model matches".into(),
            _ => format!("{name} lists no models yet"),
        }
    }

    fn render_menu(&mut self, window: &mut Window, cx: &mut Context<ModelPicker>) -> AnyElement {
        let theme = cx.theme().clone();
        let rows = self.rows(cx);
        self.highlighted = self.highlighted.min(rows.len().saturating_sub(1));
        let current = self.option("model").map(|model| model.current.clone()).unwrap_or_default();
        let empty = rows.is_empty().then(|| div().px_2p5().py_2().text_color(theme.muted_foreground).child(self.empty_line(cx)));
        let picker = cx.entity().downgrade();
        let items = rows.into_iter().enumerate().map(|(ix, row)| {
            let checked = row.command == self.command && (row.value.is_empty() || row.value == current);
            let id = if row.value.is_empty() { format!("agent-{}", row.name) } else { format!("model-{}", row.value) };
            let favorite = row.favorite();
            let starred = favorite.as_ref().is_some_and(|favorite| self.favorites.contains(favorite));
            let group = SharedString::from(format!("row-{id}"));
            let star = favorite.clone().map(|favorite| {
                let label = if starred { "Remove from favorites" } else { "Add to favorites" };
                let button = Button::new(SharedString::from(format!("star-{}", row.value)))
                    .ghost()
                    .xsmall()
                    .icon(Icon::new(if starred { IconName::StarFill } else { IconName::Star }).text_color(theme.muted_foreground))
                    .accessibility_label(label)
                    .tooltip(format!("{label} ({}D)", crate::keys::MOD))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.toggle_favorite(&favorite, cx);
                    }));
                // T3 Code shows the star on hover; the highlighted row shows it too, as cmd-d stars that row.
                div().when(!starred && ix != self.highlighted, |this| this.invisible().group_hover(group.clone(), |style| style.visible())).child(button)
            });
            let menu_picker = picker.clone();
            let item = h_flex()
                .id(SharedString::from(id))
                .group(group.clone())
                .test_support()
                .flex_none()
                .h(MENU_ROW)
                .px_2p5()
                .gap_2()
                .rounded(theme.radius)
                .cursor_pointer()
                .when(ix == self.highlighted, |this| this.bg(theme.secondary_hover))
                .hover(|this| this.bg(theme.secondary_hover))
                .children(row.mark.map(|icon| mark_icon(icon).size_4()))
                .child(div().min_w_0().truncate().child(row.name.clone()))
                .when(checked, |this| this.child(Icon::new(IconName::Check).size_4().text_color(theme.muted_foreground)))
                .child(div().flex_1())
                .children(star)
                .when(ix < 9, |this| this.child(Kbd::label(format!("{}{}", crate::keys::MOD, ix + 1))))
                .on_click(cx.listener(move |this, _, window, cx| this.pick_row(row.clone(), window, cx)));
            let Some(favorite) = favorite else { return item.into_any_element() };
            item.context_menu(move |menu, _, _| {
                let (picker, favorite) = (menu_picker.clone(), favorite.clone());
                let label = if starred { "Remove from favorites" } else { "Add to favorites" };
                menu.item(PopupMenuItem::new(label).icon(if starred { IconName::StarOff } else { IconName::Star }).on_click(move |_, _, cx| {
                    let _ = picker.update(cx, |picker, cx| picker.toggle_favorite(&favorite, cx));
                }))
            })
            .into_any_element()
        });
        let search = h_flex()
            .h(BAR)
            .px_2()
            .border_b_1()
            .border_color(theme.border)
            .child(ui::input(&self.search).appearance(false).prefix(Icon::new(IconName::Search).size_4().text_color(theme.muted_foreground)));
        let list = v_flex().flex_none().w(px(300.)).child(search).child(v_flex().id("models").max_h(px(320.)).overflow_y_scroll().p_1().children(items).children(empty));
        let columns = h_flex().items_stretch().children(self.render_rail(cx)).child(list).children(self.render_efforts(cx));
        v_flex()
            .id("model-menu")
            .test_support()
            .text_size(TEXT)
            .capture_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                let keystroke = &event.keystroke;
                if !keystroke.modifiers.secondary(cx) {
                    return;
                }
                if keystroke.key == "d" {
                    this.toggle_highlighted_favorite(cx);
                    return cx.stop_propagation();
                }
                let Some(digit) = keystroke.key.parse::<usize>().ok().filter(|digit| (1..=9).contains(digit)) else { return };
                this.pick_model(digit - 1, window, cx);
                cx.stop_propagation();
            }))
            .capture_action(cx.listener(|this, _: &MoveUp, _, cx| {
                this.highlighted = this.highlighted.saturating_sub(1);
                cx.notify();
                cx.stop_propagation();
            }))
            .capture_action(cx.listener(|this, _: &MoveDown, _, cx| {
                this.highlighted += 1;
                cx.notify();
                cx.stop_propagation();
            }))
            .capture_action(cx.listener(|this, _: &Enter, window, cx| {
                this.pick_model(this.highlighted, window, cx);
                cx.stop_propagation();
            }))
            .child(columns)
            .children(self.render_hosts(cx))
            .children(self.render_footer(window, cx))
            .into_any_element()
    }

    /// The favorites, then one mark per agent and one for the agents that run in a terminal. After the first prompt the
    /// terminal mark is disabled: its agents cannot take the thread's history.
    fn render_rail(&self, cx: &mut Context<ModelPicker>) -> Option<impl IntoElement + use<>> {
        let mut entries: Vec<(String, Icon, SharedString, bool)> = Vec::new();
        for harness in self.harnesses.iter().filter(|harness| !is_terminal(&harness.command)) {
            entries.push((harness.command.join(" "), mark_icon(harness.mark), harness.name.into(), self.can_switch_to(&harness.command)));
        }
        if self.harnesses.iter().any(|harness| is_terminal(&harness.command)) {
            entries.push((TERMINAL.into(), Icon::new(IconName::SquareTerminal), "In a terminal".into(), !self.prompted || is_terminal(&self.command)));
        }
        if entries.is_empty() {
            return None;
        }
        let theme = cx.theme().clone();
        let searching = !self.search.read(cx).value().is_empty();
        let mut buttons = Vec::new();
        for (ix, (shown, icon, name, enabled)) in std::iter::once((FAVORITES.to_string(), Icon::new(IconName::StarFill), "Favorites".into(), true)).chain(entries).enumerate() {
            let selected = !searching && shown == self.shown;
            let tooltip = if enabled { name.clone() } else { format!("{name} is unavailable in this session. Start a new session to switch agents.").into() };
            let id = if shown == FAVORITES { "harness-favorites".into() } else { SharedString::from(format!("harness-{name}")) };
            let button = Button::new(id)
                .ghost()
                .size(CONTROL)
                .icon(icon)
                .accessibility_label(name)
                .tooltip(tooltip)
                .selected(selected)
                .disabled(!enabled)
                .on_click(cx.listener(move |this, _, window, cx| this.show_entry(shown.clone(), window, cx)));
            let mark = h_flex().flex_none().gap_1().child(button).child(div().w(px(2.)).h_5().rounded_full().when(selected, |this| this.bg(theme.primary)));
            buttons.push(div().when(ix == 0, |this| this.pb_1().border_b_1().border_color(theme.border)).child(mark));
        }
        Some(v_flex().flex_none().py_1p5().pl_1p5().pr_0p5().gap_1().border_r_1().border_color(theme.border).children(buttons))
    }

    /// The computers an `agent serve` session may run on: this one, then the others with a dot for online.
    fn render_hosts(&self, cx: &mut Context<ModelPicker>) -> Option<impl IntoElement + use<>> {
        if !crate::agents::attaches(&self.command) || self.hosts.is_empty() && self.host.is_none() {
            return None;
        }
        let theme = cx.theme().clone();
        let header = div().px_2p5().pt_2().pb_1().text_xs().text_color(theme.muted_foreground).child("Runs on");
        let mut rows = vec![(None, "This Mac".to_string(), None)];
        rows.extend(self.hosts.iter().map(|(host, online)| (Some(host.clone()), host.clone(), Some(*online))));
        let items: Vec<_> = rows
            .into_iter()
            .map(|(host, name, online)| {
                let checked = host == self.host;
                h_flex()
                    .id(SharedString::from(format!("host-{name}")))
                    .test_support()
                    .h(MENU_ROW)
                    .px_2p5()
                    .gap_2()
                    .rounded(theme.radius)
                    .when(!self.prompted, |this| this.cursor_pointer().hover(|this| this.bg(theme.secondary_hover)))
                    .when(self.prompted && !checked, |this| this.opacity(0.5))
                    .children(online.map(|online| div().size_1p5().rounded_full().bg(if online { theme.success } else { theme.danger })))
                    .child(div().flex_1().child(name))
                    .when(online == Some(false), |this| this.child(div().text_xs().text_color(theme.muted_foreground).child("offline")))
                    .when(checked, |this| this.child(Icon::new(IconName::Check).size_4().text_color(theme.muted_foreground)))
                    .when(!self.prompted, |this| this.on_click(cx.listener(move |this, _, window, cx| this.pick_host(host.clone(), window, cx))))
            })
            .collect();
        Some(v_flex().p_1().border_t_1().border_color(theme.border).child(header).children(items))
    }

    /// The efforts of the current model.
    fn render_efforts(&self, cx: &mut Context<ModelPicker>) -> Option<impl IntoElement + use<>> {
        let effort = self.option("thought_level")?;
        let theme = cx.theme().clone();
        let model = self.option("model").map(|model| short_name(current_name(model)).to_string()).unwrap_or_default();
        let header = h_flex().h(BAR).px_3().justify_between().border_b_1().border_color(theme.border).text_color(theme.muted_foreground).child("Effort").child(model);
        let efforts = v_flex().p_1().children(effort.choices.iter().map(|choice| {
            let value = choice.value.clone();
            h_flex()
                .id(SharedString::from(format!("effort-{}", choice.value)))
                .test_support()
                .h(MENU_ROW)
                .px_2p5()
                .rounded(theme.radius)
                .cursor_pointer()
                .hover(|this| this.bg(theme.secondary_hover))
                .child(div().flex_1().child(choice.name.clone()))
                .when(choice.value == effort.current, |this| this.child(Icon::new(IconName::Check).size_4()))
                .on_click(cx.listener(move |this, _, window, cx| this.pick("thought_level", value.clone(), window, cx)))
        }));
        Some(v_flex().flex_none().w(px(200.)).border_l_1().border_color(theme.border).child(header).child(efforts))
    }

    /// The row under the columns, as T3 Code's: the speed and the agent's switches on the left, the mode on the right.
    /// Each shows only when the agent offers it.
    fn render_footer(&self, window: &mut Window, cx: &mut Context<ModelPicker>) -> Option<impl IntoElement + use<>> {
        let speed = self.option("speed");
        let switches: Vec<&ConfigOption> = self.options.iter().filter(|option| is_switch(option)).collect();
        let mode = self.option("mode");
        if speed.is_none() && switches.is_empty() && mode.is_none() {
            return None;
        }
        let theme = cx.theme().clone();
        // T3 Code draws each group on a filled pill, its picked segment lighter.
        let pill = || div().p_0p5().rounded(theme.radius).bg(theme.secondary);
        let speed = speed.map(|speed| {
            let values: Vec<String> = speed.choices.iter().map(|choice| choice.value.clone()).collect();
            let buttons =
                speed.choices.iter().map(|choice| Button::new(SharedString::from(format!("speed-{}", choice.value))).small().label(speed_name(choice)).selected(choice.value == speed.current));
            pill().child(ButtonGroup::new("speed").ghost().small().children(buttons).on_click(cx.listener(move |this, clicked: &Vec<usize>, window, cx| {
                if let Some(value) = clicked.first().and_then(|ix| values.get(*ix)) {
                    this.pick("speed", value.clone(), window, cx);
                }
            })))
        });
        let mut buttons = Vec::new();
        for option in switches {
            let on = option.current == "on";
            let picked = option.clone();
            let button = Button::new(SharedString::from(format!("switch-{}", option.id))).ghost().small().label(option.name.clone()).selected(on).on_click(cx.listener(move |_, _, _, cx| {
                cx.emit(Picked { option: picked.clone(), value: if on { "off" } else { "on" }.into() });
            }));
            buttons.push(pill().child(button));
        }
        let modes = mode.map(|mode| self.render_modes(mode, window, cx));
        Some(h_flex().p_2().gap_2().border_t_1().border_color(theme.border).children(speed).children(buttons).child(div().flex_1()).children(modes))
    }

    /// The mode button, which opens the modes above it.
    fn render_modes(&self, mode: &ConfigOption, _: &mut Window, cx: &mut Context<ModelPicker>) -> impl IntoElement + use<> {
        let theme = cx.theme().clone();
        let (name, _, icon) = mode.choices.iter().find(|choice| choice.value == mode.current).map_or((mode.current.clone().into(), None, None), mode_text);
        let row = Button::new("mode-row")
            .ghost()
            .small()
            .child(h_flex().gap_1p5().text_color(theme.muted_foreground).children(icon.map(|icon| Icon::empty().path(icon).size_4())).child(name).child(Icon::new(IconName::ChevronUp).size_3p5()));
        let choices: Vec<(Choice, bool)> = mode.choices.iter().map(|choice| (choice.clone(), choice.value == mode.current)).collect();
        let picker = cx.entity().downgrade();
        Popover::new("mode-menu")
            .anchor(Anchor::BottomRight)
            .p_1()
            .open(self.modes_open)
            .on_open_change(cx.listener(|this, open: &bool, _, cx| {
                this.modes_open = *open;
                cx.notify();
            }))
            .trigger(row)
            .content(move |_, _, cx| {
                let muted = cx.theme().muted_foreground;
                let hover = cx.theme().secondary_hover;
                let radius = cx.theme().radius;
                v_flex().w(px(340.)).text_size(TEXT).children(choices.iter().map(|(choice, selected)| {
                    let (name, description, icon) = mode_text(choice);
                    let (picker, value) = (picker.clone(), choice.value.clone());
                    h_flex()
                        .id(SharedString::from(format!("mode-{}", choice.value)))
                        .test_support()
                        .px_2p5()
                        .py_2()
                        .gap_2()
                        .items_start()
                        .rounded(radius)
                        .cursor_pointer()
                        .when(*selected, |this| this.bg(hover))
                        .hover(|this| this.bg(hover))
                        .children(icon.map(|icon| div().pt_0p5().child(Icon::empty().path(icon).size_4())))
                        .child(v_flex().flex_1().gap_0p5().child(name).children(description.map(|line| div().text_xs().text_color(muted).child(line))))
                        .when(*selected, |this| this.child(Icon::new(IconName::Check).size_4()))
                        .on_click(move |_, window, cx| {
                            let _ = picker.update(cx, |picker, cx| picker.pick("mode", value.clone(), window, cx));
                        })
                }))
            })
    }
}

impl Render for ModelPicker {
    fn render(&mut self, _: &mut Window, cx: &mut Context<ModelPicker>) -> impl IntoElement {
        let label = self.label();
        let theme = cx.theme();
        let model = self.option("model").and_then(|model| model.choices.iter().find(|choice| choice.value == model.current)).and_then(mark);
        let icon = model.or_else(|| self.harness(&self.command).map(|harness| harness.mark));
        let trigger =
            Button::new("picker-model").ghost().small().h_6().child(h_flex().gap_1p5().text_size(TEXT).text_color(theme.foreground).children(icon.map(|path| mark_icon(path).size_4())).child(label));
        let picker = cx.entity();
        Popover::new("model-picker")
            .anchor(Anchor::BottomRight)
            .p_0()
            .open(self.open)
            .on_open_change(cx.listener(|this, open: &bool, window, cx| this.set_open(*open, window, cx)))
            .track_focus(&self.search.focus_handle(cx))
            .trigger(trigger)
            .content(move |_, window, cx| picker.update(cx, |picker, cx| picker.render_menu(window, cx)))
            .into_any_element()
    }
}

fn mark(choice: &Choice) -> Option<&'static str> {
    model_mark(&choice.name, &choice.value)
}

/// An agent or model mark; Claude's in Anthropic's orange, as T3 Code draws it.
fn mark_icon(path: &'static str) -> Icon {
    let icon = Icon::empty().path(path);
    if path == "brands/claude.svg" { icon.text_color(rgb(CLAUDE_ORANGE)) } else { icon }
}

/// A speed's name as T3 Code shows it: Claude Code's fast mode is off or on.
fn speed_name(choice: &Choice) -> SharedString {
    match choice.value.as_str() {
        "off" => "Standard".into(),
        "on" => "Fast".into(),
        _ => choice.name.clone().into(),
    }
}

fn current_name(option: &ConfigOption) -> &str {
    option.choices.iter().find(|choice| choice.value == option.current).map_or(&option.current, |choice| &choice.name)
}

/// A model's name without its maker, as T3 Code shows "Opus 5.5" for "Claude Opus 5.5".
fn short_name(name: &str) -> &str {
    name.strip_prefix("Claude ").unwrap_or(name)
}

fn is_terminal(command: &[String]) -> bool {
    crate::agents::abilities(command).in_terminal
}

/// The rail entry of the agent `command`.
fn entry(command: &[String]) -> String {
    if is_terminal(command) { TERMINAL.into() } else { command.join(" ") }
}

/// The rows the list shows: those matching `query` from every agent, or with no query the `favorites` or the rows of
/// rail entry `shown`.
fn visible(rows: Vec<Row>, shown: &str, query: &str, favorites: &[String]) -> Vec<Row> {
    let query = query.trim().to_lowercase();
    if !query.is_empty() {
        return rows.into_iter().filter(|row| row.name.to_lowercase().contains(&query) || row.value.to_lowercase().contains(&query)).collect();
    }
    if shown == FAVORITES {
        return rows.into_iter().filter(|row| row.favorite().is_some_and(|favorite| favorites.contains(&favorite))).collect();
    }
    rows.into_iter().filter(|row| !row.guessed && row.entry() == shown).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn choice(name: &str, value: &str) -> Choice {
        Choice { value: value.into(), name: name.into(), description: String::new(), audio_input: None }
    }

    pub(super) fn options() -> Vec<ConfigOption> {
        let models = vec![choice("Claude Sonnet 5.5", "claude-sonnet-5-5"), choice("Claude Opus 5.5", "claude-opus-5-5"), choice("GPT-6-Luna", "gpt-6-luna")];
        let efforts = vec![choice("low", "low"), choice("medium", "medium")];
        let modes = vec![choice("ask", "ask"), choice("full access", "full-access")];
        vec![
            ConfigOption { id: "model".into(), name: "Model".into(), category: "model".into(), current: "claude-opus-5-5".into(), choices: models, via_mode: false, mode_revision: None },
            ConfigOption { id: "effort".into(), name: "Effort".into(), category: "thought_level".into(), current: "medium".into(), choices: efforts, via_mode: false, mode_revision: None },
            ConfigOption { id: "mode".into(), name: "Mode".into(), category: "mode".into(), current: "full-access".into(), choices: modes, via_mode: false, mode_revision: None },
        ]
    }

    #[::core::prelude::v1::test]
    fn the_list_shows_one_agents_rows_and_a_search_spans_them_all() {
        let row =
            |command: &[&str], value: &str| Row { command: command.iter().map(|arg| arg.to_string()).collect(), value: value.into(), name: value.into(), mark: None, agent: None, guessed: false };
        let rows = vec![row(&["agent", "acp"], "opus"), row(&["codex", "app-server"], "luna"), row(&["terminal", "claude"], ""), row(&["terminal", "codex"], "")];
        let values = |shown: Vec<Row>| shown.into_iter().map(|row| row.command.join(" ")).collect::<Vec<_>>();
        assert_eq!(values(visible(rows.clone(), "agent acp", "", &[])), ["agent acp"]);
        assert_eq!(values(visible(rows.clone(), TERMINAL, "", &[])), ["terminal claude", "terminal codex"]);
        assert_eq!(values(visible(rows, "agent acp", "luna", &[])), ["codex app-server"]);
    }

    #[::core::prelude::v1::test]
    fn the_star_column_lists_the_favorites_of_every_agent_and_a_guess_only_there() {
        let row = |agent: &'static str, value: &str, guessed: bool| Row { command: vec![agent.to_lowercase()], value: value.into(), name: value.into(), mark: None, agent: Some(agent), guessed };
        let rows = vec![row("Codex", "luna", false), row("Codex", "sol", false), row("Claude", "opus", false), row("Agent", "o3", true)];
        let favorites = ["Claude/opus".to_string(), "Codex/luna".to_string(), "Agent/o3".to_string()];
        let values = |shown: Vec<Row>| shown.into_iter().map(|row| row.value).collect::<Vec<_>>();
        assert_eq!(values(visible(rows.clone(), FAVORITES, "", &favorites)), ["luna", "opus", "o3"]);
        assert!(visible(rows.clone(), FAVORITES, "", &[]).is_empty());
        assert!(visible(rows, "agent", "", &favorites).is_empty(), "a guessed favorite shows under its agent");
    }

    #[::core::prelude::v1::test]
    fn only_an_on_off_option_outside_the_menus_categories_is_a_switch() {
        let option = |category: &str, values: &[&str]| ConfigOption { category: category.into(), choices: values.iter().map(|value| choice(value, value)).collect(), ..Default::default() };
        assert!(holds(&option("model_config", &["on", "off"])));
        assert!(holds(&option("speed", &["off", "on"])));
        assert!(!is_switch(&option("speed", &["off", "on"])), "the speed shows as a switch beside its own buttons");
        assert!(!holds(&option("model_config", &["on", "off", "auto"])));
    }
}

#[cfg(test)]
mod gui_tests {
    use std::cell::RefCell;
    use std::rc::Rc;

    use gpui_kit::test::TestWindowExt as _;
    use gpui_kit::{AppContext as _, TestAppContext};

    use gpui_kit::{Entity, px, size};

    use super::tests::options;
    use super::{Harness, Listed, ModelPicker, Picked};
    use crate::event::Event;
    use crate::session::Session;
    use crate::store::Store;
    use crate::ui::composer::Composer;
    use crate::ui::composer::gui_tests::open;

    /// The fake agent with a model picker on `models`, a comma list.
    fn fake(models: &str) -> Vec<String> {
        let mut command = crate::fake::command();
        command.insert(1, format!("ADE_FAKE_MODELS={models}"));
        command
    }

    /// The menu offers two agents: A, the session's, and B.
    fn offer_two(picker: &Entity<ModelPicker>, a: &[String], b: &[String], cx: &mut TestAppContext) {
        let harness = |name, command: &[String]| Harness { name, mark: "brands/agent.svg", command: command.to_vec() };
        picker.update(cx, |picker, _| picker.harnesses = vec![harness("A", a), harness("B", b)]);
    }

    /// A composer over a session of the agent `command` in a new folder `name`, whose agent is not started yet.
    fn start(cx: &mut TestAppContext, name: &str, command: &[String]) -> (gpui_kit::AnyWindowHandle, Entity<ModelPicker>, Entity<Session>) {
        cx.executor().allow_parking();
        cx.update(gpui_kit::init);
        let root = std::env::temp_dir().join(format!("ade-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let store = Rc::new(RefCell::new(Store::open(&root.join("store")).unwrap()));
        let meta = Session::new_meta(&root.to_string_lossy(), command.to_vec());
        let mut views = None;
        let window = cx.open_window(size(px(900.), px(600.)), |window, cx| {
            let session = cx.new(|cx| Session::open(store, meta, cx).unwrap());
            let composer = cx.new(|cx| Composer::new(session.clone(), window, cx));
            views = Some((composer.clone(), session));
            gpui_kit::base::Root::new(composer, window, cx)
        });
        let (composer, session) = views.unwrap();
        let picker = composer.read_with(cx, |composer, _| composer.models.clone());
        (window.into(), picker, session)
    }

    /// Waits until `done`, letting the session take in its agent's events.
    fn wait(cx: &mut TestAppContext, what: &str, done: &dyn Fn(&gpui_kit::App) -> bool) {
        crate::workspace::test_support::wait_for(what, || {
            // The session takes in the agent's events once a frame's timer fires.
            cx.executor().advance_clock(std::time::Duration::from_secs(1));
            cx.run_until_parked();
            cx.update(|cx| done(cx))
        })
    }

    fn current(session: &Session, id: &str) -> Option<String> {
        session.config.iter().find(|option| option.id == id).map(|option| option.current.clone())
    }

    #[gpui_kit::test]
    fn picking_another_agents_model_before_the_first_prompt_runs_that_agent_on_that_model(cx: &mut TestAppContext) {
        let (a, b) = (fake("a1"), fake("b1,b2"));
        let (window, picker, session) = start(cx, "picker-switch", &a);
        offer_two(&picker, &a, &b, cx);
        session.update(cx, |session, cx| session.warm(cx));
        wait(cx, "agent A", &|cx| current(session.read(cx), "model").as_deref() == Some("a1"));

        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            window.click("picker-model", cx);
            window.render_frame(cx);
            window.click("harness-B", cx);
        })
        .unwrap();
        wait(cx, "B's models", &|cx| picker.read(cx).listed.iter().any(|(_, listed)| matches!(listed, Listed::Models(models) if models.len() == 2)));
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            window.click("model-b2", cx);
        })
        .unwrap();
        wait(cx, "agent B on b2", &|cx| session.read(cx).meta.command == b && current(session.read(cx), "model").as_deref() == Some("b2"));
        session.update(cx, |session, cx| _ = session.close(cx));
    }

    #[gpui_kit::test]
    fn the_bottom_row_sets_the_agents_speed_and_its_switch(cx: &mut TestAppContext) {
        let mut a = fake("a1");
        a.insert(1, "ADE_FAKE_SWITCHES=1".into());
        let (window, _, session) = start(cx, "picker-bottom-row", &a);
        session.update(cx, |session, cx| session.warm(cx));
        wait(cx, "the agent's switches", &|cx| current(session.read(cx), "fast").as_deref() == Some("off"));
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            window.click("picker-model", cx);
            window.render_frame(cx);
            window.click("speed-on", cx);
        })
        .unwrap();
        wait(cx, "fast mode on", &|cx| current(session.read(cx), "fast").as_deref() == Some("on"));
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            window.click("switch-ultracode", cx);
        })
        .unwrap();
        wait(cx, "ultracode on", &|cx| current(session.read(cx), "ultracode").as_deref() == Some("on"));
        session.update(cx, |session, cx| _ = session.close(cx));
    }

    #[gpui_kit::test]
    fn the_star_the_row_menu_and_cmd_d_change_the_favorites_the_star_column_lists(cx: &mut TestAppContext) {
        let (window, composer, session) = open(cx, "model-menu-favorites", 900., vec![Event::Config { options: options() }]);
        let picker = composer.read_with(cx, |composer, _| composer.models.clone());
        let a = picker.read_with(cx, |picker, _| picker.command.clone());
        offer_two(&picker, &a, &["/nonexistent/b".to_string()], cx);
        let store = session.read_with(cx, |session, _| session.store());
        let favorites = || store.borrow().settings(None).favorite_models;
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            window.click("picker-model", cx);
            window.render_frame(cx);
            window.click("harness-favorites", cx);
            window.render_frame(cx);
            assert_eq!(picker.read(cx).empty_line(cx), "No favorites yet");
            window.click("harness-A", cx);
            window.render_frame(cx);
        })
        .unwrap();
        // A favorite of B, whose models the menu has not listed, set in another window; the next star reads it.
        store.borrow_mut().change_settings(None, |settings| settings.favorite_models.push("B/b1".into())).unwrap();
        cx.update_window(window, |_, window, cx| {
            // The highlighted first row shows its star without a hover.
            window.click("star-claude-sonnet-5-5", cx);
            window.render_frame(cx);
            window.right_click("model-claude-opus-5-5", cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            window.press("down", cx);
            window.press("enter", cx);
        })
        .unwrap();
        cx.run_until_parked();
        assert_eq!(favorites(), ["B/b1", "A/claude-sonnet-5-5", "A/claude-opus-5-5"]);
        assert!(picker.read_with(cx, |picker, _| picker.open), "a star closed the menu");

        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            window.click("harness-favorites", cx);
            window.render_frame(cx);
            for row in ["model-claude-sonnet-5-5", "model-claude-opus-5-5", "model-b1"] {
                assert!(window.try_find(row).is_some(), "the star column has no {row}");
            }
            assert!(window.try_find("model-gpt-6-luna").is_none(), "the star column lists a model that is no favorite");
        })
        .unwrap();
        cx.simulate_keystrokes(window, "cmd-d");
        assert_eq!(favorites(), ["B/b1", "A/claude-opus-5-5"], "cmd-d did not unstar the highlighted row");
    }

    #[gpui_kit::test]
    fn after_the_first_prompt_the_menu_hands_the_thread_to_another_agent(cx: &mut TestAppContext) {
        let (window, composer, session) = open(cx, "model-menu-locked", 900., vec![Event::User { text: "hi".into(), attachments: Vec::new() }]);
        let picker = composer.read_with(cx, |composer, _| composer.models.clone());
        let a = session.read_with(cx, |session, _| session.meta.command.clone());
        offer_two(&picker, &a, &fake("b1"), cx);
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            window.click("picker-model", cx);
            window.render_frame(cx);
            assert_ne!(window.find("harness-B").disabled(), Some(true), "another agent is not offered after the first prompt");
        })
        .unwrap();
    }

    #[gpui_kit::test]
    fn the_trigger_reads_model_and_effort_and_cmd_digit_picks_a_model(cx: &mut TestAppContext) {
        let (window, composer, _session) = open(cx, "model-menu", 900., vec![Event::Config { options: options() }]);
        let picker = composer.read_with(cx, |composer, _| composer.models.clone());
        assert_eq!(picker.read_with(cx, |picker, _| picker.label()), "Opus 5.5 medium");
        let picked = Rc::new(RefCell::new(Vec::new()));
        let seen = picked.clone();
        cx.update(|cx| cx.subscribe(&picker, move |_, Picked { option, value }, _| seen.borrow_mut().push((option.id.clone(), value.clone()))).detach());
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            window.click("picker-model", cx);
            window.render_frame(cx);
            assert!(window.try_find("model-menu").is_some(), "the menu did not open");
            window.click("effort-low", cx);
            window.click("mode-row", cx);
            window.render_frame(cx);
            window.click("mode-ask", cx);
            window.render_frame(cx);
        })
        .unwrap();
        cx.simulate_keystrokes(window, "cmd-1");
        let expected = [("effort", "low"), ("mode", "ask"), ("model", "claude-sonnet-5-5")].map(|(id, value)| (id.to_string(), value.to_string()));
        assert_eq!(*picked.borrow(), expected);
        assert!(!picker.read_with(cx, |picker, _| picker.open), "picking a model left the menu open");
    }
}
