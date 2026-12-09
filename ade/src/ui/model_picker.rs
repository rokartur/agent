//! The model menu as T3 Code lays it out: the providers in a rail, the models under a search with `cmd-1` to `cmd-9`,
//! and beside them the efforts and the mode.

use gpui_kit::base::TestSupportExt as _;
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

pub struct ModelPicker {
    options: Vec<ConfigOption>,
    search: Entity<InputState>,
    open: bool,
    modes_open: bool,
    /// The provider mark whose models show while the search is empty; the current model's when the menu opens.
    provider: Option<&'static str>,
    /// The row Enter picks.
    highlighted: usize,
    _search: Subscription,
}

/// A choice made in the menu: set `option` to `value`.
pub struct Picked {
    pub option: ConfigOption,
    pub value: String,
}

impl EventEmitter<Picked> for ModelPicker {}

impl ModelPicker {
    pub fn new(window: &mut Window, cx: &mut Context<ModelPicker>) -> ModelPicker {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("Search models..."));
        let subscription = cx.subscribe(&search, |this, _, event: &InputEvent, cx| {
            if let InputEvent::Change = event {
                this.highlighted = 0;
                cx.notify();
            }
        });
        ModelPicker { options: Vec::new(), search, open: false, modes_open: false, provider: None, highlighted: 0, _search: subscription }
    }

    pub fn set_options(&mut self, options: Vec<ConfigOption>, cx: &mut Context<ModelPicker>) {
        if self.options != options {
            self.options = options;
            cx.notify();
        }
    }

    pub fn show(&mut self, window: &mut Window, cx: &mut Context<ModelPicker>) {
        self.set_open(true, window, cx);
    }

    fn set_open(&mut self, open: bool, window: &mut Window, cx: &mut Context<ModelPicker>) {
        self.open = open;
        self.modes_open = false;
        if open {
            self.provider = self.option("model").and_then(|model| model.choices.iter().find(|choice| choice.value == model.current)).and_then(mark);
            self.highlighted = 0;
            self.search.update(cx, |search, cx| search.set_value("", window, cx));
        }
        cx.notify();
    }

    fn option(&self, category: &str) -> Option<&ConfigOption> {
        self.options.iter().find(|option| option.category == category)
    }

    fn models(&self, cx: &App) -> Vec<Choice> {
        let Some(model) = self.option("model") else { return Vec::new() };
        visible(&model.choices, self.provider, &self.search.read(cx).value())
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
        if let Some(choice) = self.models(cx).into_iter().nth(row) {
            self.pick("model", choice.value, window, cx);
        }
    }

    /// The trigger's text, as T3 Code's "Opus 5.5 medium".
    fn label(&self) -> Option<String> {
        let model = self.option("model").map(|model| short_name(current_name(model)));
        let effort = self.option("thought_level").map(current_name);
        match (model, effort) {
            (Some(model), Some(effort)) => Some(format!("{model} {effort}")),
            (model, effort) => model.or(effort).map(str::to_string),
        }
    }

    fn render_menu(&mut self, window: &mut Window, cx: &mut Context<ModelPicker>) -> AnyElement {
        let theme = cx.theme().clone();
        let models = self.models(cx);
        self.highlighted = self.highlighted.min(models.len().saturating_sub(1));
        let current = self.option("model").map(|model| model.current.clone()).unwrap_or_default();
        let rows = models.iter().enumerate().map(|(row, choice)| {
            let value = choice.value.clone();
            h_flex()
                .id(SharedString::from(format!("model-{}", choice.value)))
                .test_support()
                .flex_none()
                .h(MENU_ROW)
                .px_2p5()
                .gap_2()
                .rounded(theme.radius)
                .cursor_pointer()
                .when(row == self.highlighted, |this| this.bg(theme.secondary_hover))
                .hover(|this| this.bg(theme.secondary_hover))
                .children(model_mark(&choice.name, &choice.value).map(|icon| Icon::empty().path(icon).size_4()))
                .child(div().min_w_0().truncate().child(choice.name.clone()))
                .when(choice.value == current, |this| this.child(Icon::new(IconName::Check).size_4().text_color(theme.muted_foreground)))
                .child(div().flex_1())
                .when(row < 9, |this| this.child(Kbd::label(format!("⌘{}", row + 1))))
                .on_click(cx.listener(move |this, _, window, cx| this.pick("model", value.clone(), window, cx)))
        });
        let search = h_flex()
            .h(px(44.))
            .px_2()
            .border_b_1()
            .border_color(theme.border)
            .child(Input::new(&self.search).appearance(false).prefix(Icon::new(IconName::Search).size_4().text_color(theme.muted_foreground)));
        let list = v_flex().flex_none().w(px(300.)).child(search).child(v_flex().id("models").max_h(px(320.)).overflow_y_scroll().p_1().children(rows));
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

    /// One mark per provider among the models, when there is more than one.
    fn render_rail(&self, cx: &mut Context<ModelPicker>) -> Option<impl IntoElement + use<>> {
        let model = self.option("model")?;
        let mut providers = Vec::new();
        for choice in &model.choices {
            let provider = mark(choice);
            if !providers.contains(&provider) {
                providers.push(provider);
            }
        }
        if providers.len() < 2 {
            return None;
        }
        let theme = cx.theme().clone();
        let searching = !self.search.read(cx).value().is_empty();
        let buttons = providers.into_iter().map(|provider| {
            let icon = provider.map_or(Icon::new(IconName::Bot), |path| Icon::empty().path(path));
            let selected = !searching && provider == self.provider;
            let name = provider.and_then(|path| path.strip_prefix("brands/")?.strip_suffix(".svg")).unwrap_or("other");
            let button = Button::new(SharedString::from(format!("provider-{name}"))).ghost().size(CONTROL).icon(icon).accessibility_label(name).tooltip(name).selected(selected).on_click(cx.listener(
                move |this, _, window, cx| {
                    this.provider = provider;
                    this.highlighted = 0;
                    this.search.update(cx, |search, cx| search.set_value("", window, cx));
                    cx.notify();
                },
            ));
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
        let Some(label) = self.label() else { return div().into_any_element() };
        let theme = cx.theme();
        let icon = self.option("model").and_then(|model| model.choices.iter().find(|choice| choice.value == model.current)).and_then(mark);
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

/// The models the list shows: those matching `query` from every provider, or with no query those of `provider`.
fn visible(choices: &[Choice], provider: Option<&'static str>, query: &str) -> Vec<Choice> {
    let query = query.trim().to_lowercase();
    if !query.is_empty() {
        return choices.iter().filter(|choice| choice.name.to_lowercase().contains(&query) || choice.value.to_lowercase().contains(&query)).cloned().collect();
    }
    choices.iter().filter(|choice| mark(choice) == provider).cloned().collect()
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
    fn the_list_shows_one_providers_models_and_a_search_spans_them_all() {
        let models = &options()[0].choices;
        let names = |shown: Vec<Choice>| shown.into_iter().map(|choice| choice.name).collect::<Vec<_>>();
        assert_eq!(names(visible(models, Some("brands/claude.svg"), "")), ["Claude Sonnet 5.5", "Claude Opus 5.5"]);
        assert_eq!(names(visible(models, Some("brands/claude.svg"), "luna")), ["GPT-6-Luna"]);
    }
}

#[cfg(test)]
mod gui_tests {
    use std::cell::RefCell;
    use std::rc::Rc;

    use gpui_kit::test::TestWindowExt as _;
    use gpui_kit::{AppContext as _, TestAppContext};

    use super::Picked;
    use super::tests::options;
    use crate::event::Event;
    use crate::ui::composer::gui_tests::open;

    #[gpui_kit::test]
    fn the_trigger_reads_model_and_effort_and_cmd_digit_picks_a_model(cx: &mut TestAppContext) {
        let (window, composer, _session) = open(cx, "model-menu", 900., vec![Event::Config { options: options() }]);
        let picker = composer.read_with(cx, |composer, _| composer.models.clone());
        assert_eq!(picker.read_with(cx, |picker, _| picker.label()), Some("Opus 5.5 medium".into()));
        let picked = Rc::new(RefCell::new(Vec::new()));
        let seen = picked.clone();
        cx.update(|cx| cx.subscribe(&picker, move |_, Picked { option, value }, _| seen.borrow_mut().push((option.id.clone(), value.clone()))).detach());
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            window.click("picker-model", cx);
            window.render_frame(cx);
            assert!(window.try_find("model-menu").is_some(), "the menu did not open");
            assert!(window.try_find("model-gpt-6-luna").is_none(), "another provider's model shows without a search");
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
