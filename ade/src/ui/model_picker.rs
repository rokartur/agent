//! The model menu as T3 Code lays it out: the agents in a rail, the models of one under a search with `cmd-1` to
//! `cmd-9`, and beside them the efforts and the mode. Picking another agent's model switches the session's agent,
//! which ADE allows until the first prompt.

use gpui_kit::base::{Disableable as _, TestSupportExt as _};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Enter, Input, InputEvent, InputState, MoveDown, MoveUp};
use gpui_kit::component::kbd::Kbd;
use gpui_kit::component::popover::Popover;
use gpui_kit::component::{ActiveTheme as _, Icon, IconName, Selectable as _, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::event::{Choice, ConfigOption};
use crate::ui::arc::{CONTROL, MENU_ROW, TEXT};
use crate::ui::composer::{mode_text, model_mark};

/// The categories this menu sets.
pub const CATEGORIES: [&str; 3] = ["model", "thought_level", "mode"];
/// The rail entry that holds the agents running in their own TUI, which list no models.
const TERMINAL: &str = "terminal";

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
    /// The session's agent, its folder, and whether it got a prompt: after one, its agent stays.
    command: Vec<String>,
    cwd: String,
    prompted: bool,
    /// The models of the other agents shown since the menu opened, each read from a start of that agent.
    listed: Vec<(String, Listed)>,
    search: Entity<InputState>,
    open: bool,
    modes_open: bool,
    /// The rail entry whose rows show while the search is empty: an agent's command line, or `TERMINAL`.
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
}

impl Row {
    /// The rail entry the row is under.
    fn entry(&self) -> String {
        entry(&self.command)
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
    pub fn new(harnesses: Vec<Harness>, window: &mut Window, cx: &mut Context<ModelPicker>) -> ModelPicker {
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
            command: Vec::new(),
            cwd: String::new(),
            prompted: false,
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
        if (&self.command, &self.cwd, self.prompted) != (&command, &cwd, prompted) {
            (self.command, self.cwd, self.prompted) = (command, cwd, prompted);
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
            self.shown = entry(&self.command);
            self.highlighted = 0;
            self.search.update(cx, |search, cx| search.set_value("", window, cx));
        }
        cx.notify();
    }

    fn option(&self, category: &str) -> Option<&ConfigOption> {
        self.options.iter().find(|option| option.category == category)
    }

    /// The session's agent may become `command`: always before the first prompt, after it only the one it runs.
    fn can_switch_to(&self, command: &[String]) -> bool {
        !self.prompted || command == self.command
    }

    fn harness(&self, command: &[String]) -> Option<&Harness> {
        self.harnesses.iter().find(|harness| harness.command == command)
    }

    /// Every row the menu knows: the session agent's models, the models listed of the others, the terminal agents.
    fn all_rows(&self) -> Vec<Row> {
        let mut rows = Vec::new();
        for choice in self.option("model").into_iter().flat_map(|model| &model.choices) {
            rows.push(Row { command: self.command.clone(), value: choice.value.clone(), name: choice.name.clone(), mark: mark(choice) });
        }
        for (listed, models) in &self.listed {
            let (Some(harness), Listed::Models(models)) = (self.harnesses.iter().find(|harness| harness.command.join(" ") == *listed), models) else { continue };
            for choice in models {
                rows.push(Row { command: harness.command.clone(), value: choice.value.clone(), name: choice.name.clone(), mark: mark(choice) });
            }
        }
        for harness in self.harnesses.iter().filter(|harness| is_terminal(&harness.command)) {
            rows.push(Row { command: harness.command.clone(), value: String::new(), name: harness.name.into(), mark: Some(harness.mark) });
        }
        rows.retain(|row| self.can_switch_to(&row.command));
        rows
    }

    fn rows(&self, cx: &App) -> Vec<Row> {
        visible(self.all_rows(), &self.shown, &self.search.read(cx).value())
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

    /// Shows the rows of rail entry `shown`. Another agent's models come from a start of that agent in the session's
    /// folder, which closes once it lists them: ADE knows an agent's models only from the agent.
    fn show_entry(&mut self, shown: String, window: &mut Window, cx: &mut Context<ModelPicker>) {
        self.shown = shown.clone();
        self.highlighted = 0;
        self.search.update(cx, |search, cx| search.set_value("", window, cx));
        cx.notify();
        let Some(harness) = self.harnesses.iter().find(|harness| harness.command.join(" ") == shown).cloned() else { return };
        if harness.command == self.command || self.listed.iter().any(|(listed, _)| *listed == shown) {
            return;
        }
        self.listed.push((shown.clone(), Listed::Loading));
        let cwd = self.cwd.clone();
        cx.spawn(async move |this, cx| {
            let listed = match crate::agents::models(&harness.command, &cwd).await {
                Ok(models) => Listed::Models(models),
                Err(error) => Listed::Failed(error),
            };
            let _ = this.update(cx, |this, cx| {
                // Gone when the menu closed meanwhile.
                if let Some((_, slot)) = this.listed.iter_mut().find(|(listed, _)| *listed == shown) {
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
        match (model, effort) {
            (Some(model), Some(effort)) => format!("{model} {effort}"),
            (Some(model), None) => model.to_string(),
            _ => self.harness(&self.command).map_or("Agent", |harness| harness.name).to_string(),
        }
    }

    /// What the list says in place of rows: the shown agent is starting, failed, or lists nothing.
    fn empty_line(&self, cx: &App) -> String {
        let name = self.harnesses.iter().find(|harness| harness.command.join(" ") == self.shown).map_or("The agent", |harness| harness.name);
        match self.listed.iter().find(|(listed, _)| *listed == self.shown).map(|(_, listed)| listed) {
            Some(Listed::Loading) => format!("Starting {name} to list its models"),
            Some(Listed::Failed(error)) => format!("{name} did not start: {error}"),
            _ if !self.search.read(cx).value().is_empty() => "No model matches".into(),
            _ => format!("{name} lists no models yet"),
        }
    }

    fn render_menu(&mut self, window: &mut Window, cx: &mut Context<ModelPicker>) -> AnyElement {
        let theme = cx.theme().clone();
        let rows = self.rows(cx);
        self.highlighted = self.highlighted.min(rows.len().saturating_sub(1));
        let current = self.option("model").map(|model| model.current.clone()).unwrap_or_default();
        let empty = rows.is_empty().then(|| div().px_2p5().py_2().text_color(theme.muted_foreground).child(self.empty_line(cx)));
        let items = rows.into_iter().enumerate().map(|(ix, row)| {
            let checked = row.command == self.command && (row.value.is_empty() || row.value == current);
            let id = if row.value.is_empty() { format!("agent-{}", row.name) } else { format!("model-{}", row.value) };
            h_flex()
                .id(SharedString::from(id))
                .test_support()
                .flex_none()
                .h(MENU_ROW)
                .px_2p5()
                .gap_2()
                .rounded(theme.radius)
                .cursor_pointer()
                .when(ix == self.highlighted, |this| this.bg(theme.secondary_hover))
                .hover(|this| this.bg(theme.secondary_hover))
                .children(row.mark.map(|icon| Icon::empty().path(icon).size_4()))
                .child(div().min_w_0().truncate().child(row.name.clone()))
                .when(checked, |this| this.child(Icon::new(IconName::Check).size_4().text_color(theme.muted_foreground)))
                .child(div().flex_1())
                .when(ix < 9, |this| this.child(Kbd::label(format!("⌘{}", ix + 1))))
                .on_click(cx.listener(move |this, _, window, cx| this.pick_row(row.clone(), window, cx)))
        });
        let search = h_flex()
            .h(px(44.))
            .px_2()
            .border_b_1()
            .border_color(theme.border)
            .child(Input::new(&self.search).appearance(false).prefix(Icon::new(IconName::Search).size_4().text_color(theme.muted_foreground)));
        let list = v_flex().flex_none().w(px(300.)).child(search).child(v_flex().id("models").max_h(px(320.)).overflow_y_scroll().p_1().children(items).children(empty));
        h_flex()
            .id("model-menu")
            .test_support()
            .items_stretch()
            .text_size(TEXT)
            .capture_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                let keystroke = &event.keystroke;
                let Some(digit) = keystroke.key.parse::<usize>().ok().filter(|digit| (1..=9).contains(digit)) else { return };
                if keystroke.modifiers.platform {
                    this.pick_model(digit - 1, window, cx);
                    cx.stop_propagation();
                }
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
            .children(self.render_rail(cx))
            .child(list)
            .children(self.render_settings(window, cx))
            .into_any_element()
    }

    /// One mark per agent, and one for the agents that run in a terminal, when there is more than one. After the first
    /// prompt the others are disabled, as T3 Code does for a thread that cannot hand off to another provider.
    fn render_rail(&self, cx: &mut Context<ModelPicker>) -> Option<impl IntoElement + use<>> {
        let mut entries: Vec<(String, &'static str, SharedString, bool)> = Vec::new();
        for harness in self.harnesses.iter().filter(|harness| !is_terminal(&harness.command)) {
            entries.push((harness.command.join(" "), harness.mark, harness.name.into(), self.can_switch_to(&harness.command)));
        }
        if self.harnesses.iter().any(|harness| is_terminal(&harness.command)) {
            entries.push((TERMINAL.into(), "", "In a terminal".into(), !self.prompted || is_terminal(&self.command)));
        }
        if entries.len() < 2 {
            return None;
        }
        let theme = cx.theme().clone();
        let searching = !self.search.read(cx).value().is_empty();
        let buttons = entries.into_iter().map(|(shown, mark, name, enabled)| {
            let selected = !searching && shown == self.shown;
            let icon = if shown == TERMINAL { Icon::new(IconName::SquareTerminal) } else { Icon::empty().path(mark) };
            let tooltip = if enabled { name.clone() } else { format!("{name} is unavailable in this session. Start a new session to switch agents.").into() };
            let button = Button::new(SharedString::from(format!("harness-{name}")))
                .ghost()
                .size(CONTROL)
                .icon(icon)
                .accessibility_label(name)
                .tooltip(tooltip)
                .selected(selected)
                .disabled(!enabled)
                .on_click(cx.listener(move |this, _, window, cx| this.show_entry(shown.clone(), window, cx)));
            h_flex().flex_none().gap_1().child(button).child(div().w(px(2.)).h_5().rounded_full().when(selected, |this| this.bg(theme.primary)))
        });
        Some(v_flex().flex_none().py_1p5().pl_1p5().pr_0p5().gap_1().border_r_1().border_color(theme.border).children(buttons))
    }

    /// The efforts of the current model, and the mode under them.
    fn render_settings(&self, window: &mut Window, cx: &mut Context<ModelPicker>) -> Option<impl IntoElement + use<>> {
        let effort = self.option("thought_level");
        let mode = self.option("mode");
        if effort.is_none() && mode.is_none() {
            return None;
        }
        let theme = cx.theme().clone();
        let model = self.option("model").map(|model| short_name(current_name(model)).to_string()).unwrap_or_default();
        let header = h_flex().h(px(44.)).px_3().justify_between().border_b_1().border_color(theme.border).text_color(theme.muted_foreground).child("Effort").child(model);
        let efforts = effort.map(|effort| {
            v_flex().p_1().children(effort.choices.iter().map(|choice| {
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
            }))
        });
        let modes = mode.map(|mode| self.render_modes(mode, window, cx));
        Some(v_flex().flex_none().w(px(200.)).border_l_1().border_color(theme.border).when(effort.is_some(), |this| this.child(header)).children(efforts).children(modes))
    }

    /// The mode row, which opens the modes beside the menu.
    fn render_modes(&self, mode: &ConfigOption, _: &mut Window, cx: &mut Context<ModelPicker>) -> impl IntoElement + use<> {
        let theme = cx.theme().clone();
        let current = mode.choices.iter().find(|choice| choice.value == mode.current).map_or(mode.current.clone().into(), |choice| mode_text(choice).0);
        let row = Button::new("mode-row").ghost().bg(theme.secondary).w_full().h(px(48.)).child(
            h_flex()
                .w_full()
                .justify_between()
                .child(v_flex().items_start().child(div().text_xs().text_color(theme.muted_foreground).child("Mode")).child(current))
                .child(Icon::new(IconName::ChevronRight).size_4().text_color(theme.muted_foreground)),
        );
        let choices: Vec<(Choice, bool)> = mode.choices.iter().map(|choice| (choice.clone(), choice.value == mode.current)).collect();
        let picker = cx.entity().downgrade();
        let menu = Popover::new("mode-menu")
            .anchor(Anchor::LeftCenter)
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
                    let (name, description, _) = mode_text(choice);
                    let (picker, value) = (picker.clone(), choice.value.clone());
                    h_flex()
                        .id(SharedString::from(format!("mode-{}", choice.value)))
                        .test_support()
                        .px_2p5()
                        .py_2()
                        .gap_2()
                        .rounded(radius)
                        .cursor_pointer()
                        .when(*selected, |this| this.bg(hover))
                        .hover(|this| this.bg(hover))
                        .child(v_flex().flex_1().gap_0p5().child(name).children(description.map(|line| div().text_xs().text_color(muted).child(line))))
                        .when(*selected, |this| this.child(Icon::new(IconName::Check).size_4()))
                        .on_click(move |_, window, cx| {
                            let _ = picker.update(cx, |picker, cx| picker.pick("mode", value.clone(), window, cx));
                        })
                }))
            });
        div().p_1().border_t_1().border_color(theme.border).child(menu)
    }
}

impl Render for ModelPicker {
    fn render(&mut self, _: &mut Window, cx: &mut Context<ModelPicker>) -> impl IntoElement {
        let label = self.label();
        let theme = cx.theme();
        let model = self.option("model").and_then(|model| model.choices.iter().find(|choice| choice.value == model.current)).and_then(mark);
        let icon = model.or_else(|| self.harness(&self.command).map(|harness| harness.mark));
        let trigger = Button::new("picker-model")
            .ghost()
            .small()
            .h_6()
            .child(h_flex().gap_1p5().text_size(TEXT).text_color(theme.foreground).children(icon.map(|path| Icon::empty().path(path).size_4())).child(label));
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

fn current_name(option: &ConfigOption) -> &str {
    option.choices.iter().find(|choice| choice.value == option.current).map_or(&option.current, |choice| &choice.name)
}

/// A model's name without its maker, as T3 Code shows "Opus 5.5" for "Claude Opus 5.5".
fn short_name(name: &str) -> &str {
    name.strip_prefix("Claude ").unwrap_or(name)
}

fn is_terminal(command: &[String]) -> bool {
    command.first().is_some_and(|program| program == TERMINAL)
}

/// The rail entry of the agent `command`.
fn entry(command: &[String]) -> String {
    if is_terminal(command) { TERMINAL.into() } else { command.join(" ") }
}

/// The rows the list shows: those matching `query` from every agent, or with no query those of rail entry `shown`.
fn visible(rows: Vec<Row>, shown: &str, query: &str) -> Vec<Row> {
    let query = query.trim().to_lowercase();
    if !query.is_empty() {
        return rows.into_iter().filter(|row| row.name.to_lowercase().contains(&query) || row.value.to_lowercase().contains(&query)).collect();
    }
    rows.into_iter().filter(|row| row.entry() == shown).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn choice(name: &str, value: &str) -> Choice {
        Choice { value: value.into(), name: name.into(), description: String::new() }
    }

    pub(super) fn options() -> Vec<ConfigOption> {
        let models = vec![choice("Claude Sonnet 5.5", "claude-sonnet-5-5"), choice("Claude Opus 5.5", "claude-opus-5-5"), choice("GPT-6-Luna", "gpt-6-luna")];
        let efforts = vec![choice("low", "low"), choice("medium", "medium")];
        let modes = vec![choice("ask", "ask"), choice("full access", "full-access")];
        vec![
            ConfigOption { id: "model".into(), name: "Model".into(), category: "model".into(), current: "claude-opus-5-5".into(), choices: models, via_mode: false },
            ConfigOption { id: "effort".into(), name: "Effort".into(), category: "thought_level".into(), current: "medium".into(), choices: efforts, via_mode: false },
            ConfigOption { id: "mode".into(), name: "Mode".into(), category: "mode".into(), current: "full-access".into(), choices: modes, via_mode: false },
        ]
    }

    #[::core::prelude::v1::test]
    fn the_list_shows_one_agents_rows_and_a_search_spans_them_all() {
        let row = |command: &[&str], value: &str| Row { command: command.iter().map(|arg| arg.to_string()).collect(), value: value.into(), name: value.into(), mark: None };
        let rows = vec![row(&["agent", "acp"], "opus"), row(&["codex", "app-server"], "luna"), row(&["terminal", "claude"], ""), row(&["terminal", "codex"], "")];
        let values = |shown: Vec<Row>| shown.into_iter().map(|row| row.command.join(" ")).collect::<Vec<_>>();
        assert_eq!(values(visible(rows.clone(), "agent acp", "")), ["agent acp"]);
        assert_eq!(values(visible(rows.clone(), TERMINAL, "")), ["terminal claude", "terminal codex"]);
        assert_eq!(values(visible(rows, "agent acp", "luna")), ["codex app-server"]);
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

    #[gpui_kit::test]
    fn picking_another_agents_model_before_the_first_prompt_runs_that_agent_on_that_model(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        cx.update(gpui_kit::init);
        let root = std::env::temp_dir().join(format!("ade-picker-switch-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let (a, b) = (fake("a1"), fake("b1,b2"));
        let store = Rc::new(RefCell::new(Store::open(&root.join("store")).unwrap()));
        let meta = Session::new_meta(&root.to_string_lossy(), a.clone());
        let mut views = None;
        let window = cx.open_window(size(px(900.), px(600.)), |window, cx| {
            let session = cx.new(|cx| Session::open(store, meta, cx).unwrap());
            let composer = cx.new(|cx| Composer::new(session.clone(), window, cx));
            views = Some((composer.clone(), session));
            gpui_kit::base::Root::new(composer, window, cx)
        });
        let (composer, session) = views.unwrap();
        let picker = composer.read_with(cx, |composer, _| composer.models.clone());
        offer_two(&picker, &a, &b, cx);
        let model = |session: &Session| session.config.iter().find(|option| option.category == "model").map(|option| option.current.clone());
        let wait = |cx: &mut TestAppContext, what: &str, done: &dyn Fn(&gpui_kit::App) -> bool| {
            crate::workspace::tests::wait_for(what, || {
                // The session takes in the agent's events once a frame's timer fires.
                cx.executor().advance_clock(std::time::Duration::from_secs(1));
                cx.run_until_parked();
                cx.update(|cx| done(cx))
            })
        };
        session.update(cx, |session, cx| session.warm(cx));
        wait(cx, "agent A", &|cx| model(session.read(cx)).as_deref() == Some("a1"));

        cx.update_window(window.into(), |_, window, cx| {
            window.render_frame(cx);
            window.click("picker-model", cx);
            window.render_frame(cx);
            window.click("harness-B", cx);
        })
        .unwrap();
        wait(cx, "B's models", &|cx| picker.read(cx).listed.iter().any(|(_, listed)| matches!(listed, Listed::Models(models) if models.len() == 2)));
        cx.update_window(window.into(), |_, window, cx| {
            window.render_frame(cx);
            window.click("model-b2", cx);
        })
        .unwrap();
        wait(cx, "agent B on b2", &|cx| session.read(cx).meta.command == b && model(session.read(cx)).as_deref() == Some("b2"));
        session.update(cx, |session, cx| _ = session.close(cx));
    }

    #[gpui_kit::test]
    fn after_the_first_prompt_the_menu_offers_no_other_agent(cx: &mut TestAppContext) {
        let (window, composer, session) = open(cx, "model-menu-locked", 900., vec![Event::User { text: "hi".into(), attachments: Vec::new() }]);
        let picker = composer.read_with(cx, |composer, _| composer.models.clone());
        let a = session.read_with(cx, |session, _| session.meta.command.clone());
        offer_two(&picker, &a, &fake("b1"), cx);
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            window.click("picker-model", cx);
            window.render_frame(cx);
            assert_eq!(window.find("harness-B").disabled(), Some(true), "another agent is offered after the first prompt");
            window.click("harness-B", cx);
            window.render_frame(cx);
        })
        .unwrap();
        cx.run_until_parked();
        assert!(picker.read_with(cx, |picker, _| picker.listed.is_empty()), "the other agent was started to list its models");
        assert_eq!(session.read_with(cx, |session, _| session.meta.command.clone()), a);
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
