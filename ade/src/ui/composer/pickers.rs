//! The composer's pickers, each a button with a menu of its own: the agent, the model, how much it reasons, what it may do
//! without asking and what else the agent offers. The model's and the reasoning's look after T3 Code's
//! `ProviderModelPicker.tsx` and `ComposerModelEffort.tsx` at b8dbec2. Copyright (c) 2026 T3 Tools Inc. MIT license in
//! ade/web/public/licenses/t3-code-MIT.txt.

mod limits;
mod panel;

use std::collections::BTreeSet;
use std::rc::Rc;

use ade_core::event::ConfigOption;
use ade_host::shell::AppHandle;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, ElementId, Entity, EventEmitter, Hsla, Keystroke, Role, SharedString, Subscription, Window, div, px, rgb};
use serde_json::Value;

use self::limits::{Asked, Span};
use self::panel::Panel;
use super::models::{self, Choice, Harness};
use super::parallel::Parallel;
use crate::host;
use crate::i18n::tr;
use crate::look::{duration, fade, look, page, radius, text};
use crate::query::{self, Held};
use crate::ui::icons::{brand, icon};
use crate::ui::kit::menu::{Item, Items, Menu};
use crate::ui::kit::overlay::{Align, Side, Trigger};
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
    pub id: String,
    pub agents: Vec<Harness>,
    /// The command line of the session's agent.
    pub agent: Vec<String>,
    pub config: Vec<ConfigOption>,
    /// Codex runs on the account's ChatGPT connection, which has no speed options.
    pub chatgpt: bool,
    /// Little room: the buttons show their icons alone, but for the model's.
    pub compact: bool,
    pub disabled: bool,
}

pub struct Pickers {
    session: Session,
    parallel: Entity<Parallel>,
    favorites: Held<Vec<String>>,
    /// The favorite being written, and why the last one was not.
    starring: bool,
    error: SharedString,
    panel: Option<Panel>,
    /// The menu that closed, shown as it was while it fades.
    leaving: Option<Panel>,
    /// The effort's own menu, opened by its command.
    effort: bool,
    /// Its command opened it, not a press on its button.
    by_command: bool,
    /// The limits, asked for once the models open.
    limits: Option<(Asked, Subscription)>,
    /// Antigravity's limits, once the user had them checked, and whether they are being checked.
    antigravity: Option<Vec<Span>>,
    checking: bool,
    _heard: [Subscription; 2],
}

impl EventEmitter<PickerEvent> for Pickers {}

/// The mark of a provider where Agent ships one (ade/assets/brands).
pub fn brand_of(provider: &str) -> Option<&'static str> {
    Some(match provider {
        "anthropic" => "claude",
        "openai-codex" | "codex" | "openai" => "openai",
        "xai" | "grok" => "grok",
        "google" | "gemini" | "antigravity" => "gemini",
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

/// The color of a mark that has one of its own.
fn brand_color(mark: &str) -> Option<Hsla> {
    let color = match mark {
        "claude" => 0xd97757,
        "deepseek" => 0x4d6bfe,
        "gemini" | "geminicli" => 0x4285f4,
        "mistral" => 0xfa520f,
        "qwen" => 0x615ced,
        _ => return None,
    };
    Some(rgb(color).into())
}

/// The mark of whose model this is, else the first letter of the provider's name.
fn logo(choice: &Choice, size: f32) -> AnyElement {
    let provider = models::provider_of(choice);
    match brand_of(provider).or_else(|| brand_of(models::maker_of(choice)?)) {
        Some(mark) => div().flex().flex_none().when_some(brand_color(mark), |slot, color| slot.text_color(color)).child(brand(mark, size)).into_any_element(),
        None => {
            let letter = provider.chars().next().map(|letter| letter.to_uppercase().to_string()).unwrap_or_default();
            text(div(), 500, size * 0.75, size).flex().flex_none().size(px(size)).justify_center().child(SharedString::from(letter)).into_any_element()
        }
    }
}

/// Whether this picker is how fast the answers come: the built-in agent's speed, Codex's service tier.
fn is_speed(option: &ConfigOption) -> bool {
    option.category == "speed" || option.id == "serviceTier"
}

/// A bolt for a speed over the standard one, two for the fastest.
fn bolts(speed: &str, size: f32) -> Option<AnyElement> {
    let count = match speed {
        "standard" | "default" => return None,
        "ultrafast" => 2,
        _ => 1,
    };
    let bolt = |at: usize| div().flex().flex_none().when(at > 0, |bolt| bolt.ml(px(size * -0.45))).child(icon("zap", size));
    Some(div().flex().flex_none().children((0..count).map(bolt)).into_any_element())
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
        Pickers {
            session: Session::default(),
            parallel,
            favorites,
            starring: false,
            error: SharedString::default(),
            panel: None,
            leaving: None,
            effort: false,
            by_command: false,
            limits: None,
            antigravity: None,
            checking: false,
            _heard: heard,
        }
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
                panel.rail = (0..=panel::names(&rows).len()).map(|_| cx.focus_handle()).collect();
            }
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
        if option.category == "model" {
            models::record_model(&self.provider(), value, cx);
        }
        cx.emit(PickerEvent::Option(option.clone(), value.into()));
        cx.notify();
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

    /// The name of the session's agent; None for one that is not offered.
    pub fn agent_name(&self) -> Option<String> {
        self.session.agents.iter().find(|harness| harness.command == self.session.agent).map(|harness| harness.name.clone())
    }

    /// Opens or closes the reasoning levels.
    pub fn toggle_effort(&mut self, cx: &mut Context<Self>) {
        if !self.session.disabled && models::effort_of(&self.session.config).is_some() {
            self.effort = !self.effort;
            self.by_command = self.effort;
            cx.notify();
        }
    }

    pub(super) fn harnesses(&self) -> Vec<Harness> {
        models::harness_choices(&self.session.agents, &self.session.agent)
    }
}

/// Where a press on Move up or Move down puts the model; None at the end of its half.
fn neighbour(rows: &[Choice], favorites: &BTreeSet<String>, value: &str, down: bool) -> Option<usize> {
    let at = rows.iter().position(|row| row.value == value)?;
    let to = if down { at + 1 } else { at.checked_sub(1)? };
    rows.get(to).filter(|other| favorites.contains(&other.value) == favorites.contains(value)).map(|_| to)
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
    /// What follows the label.
    after: Option<AnyElement>,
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
            .children(self.after)
            .children(ring);
        let words = self.tip;
        match self.keys {
            Some(keys) => Tooltip::rich(move |_, _| div().flex().items_center().gap(px(6.)).child(words.clone()).child(Kbd::new(keys))).on(button),
            None => tip(button, words),
        }
    }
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
    /// The menu of a picker that is no model. `more` are the pickers under the levels of the reasoning.
    fn select(&self, at: usize, option: &ConfigOption, more: Vec<ConfigOption>, cx: &mut Context<Self>) -> AnyElement {
        let current = option.choices.iter().find(|choice| choice.value == option.current);
        let shown = SharedString::from(current.map_or(option.name.as_str(), models::label).to_string());
        let effort = option.category == "thought_level";
        let as_bars = effort && crate::prefs::get(cx).effort_display == crate::prefs::EffortDisplay::Bars;
        let drawn = as_bars.then(|| bars(&option.choices, &option.current)).flatten();
        let glyph = match option.category.as_str() {
            _ if drawn.is_some() => None,
            "thought_level" => Some("gauge"),
            "mode" if is_full_access(&option.current) => Some("mode-full-access"),
            "mode" => Some("mode-auto"),
            _ if self.session.compact => Some("settings-2"),
            _ => None,
        };
        let alone = drawn.is_some() || self.session.compact;
        let glyph = drawn.or_else(|| Some(icon(glyph?, 14.).into_any_element()));
        let title = if effort { tr("Reasoning", cx) } else { option.name.clone().into() };
        let button = {
            let (title, disabled, keys) = (title.clone(), self.session.disabled, (option.category == "mode").then_some(MODE_KEYS));
            let name = SharedString::from(format!("{}: {shown}", option.name));
            // An icon alone tells its value in words.
            let title = if alone { format!("{title}: {shown}").into() } else { title };
            move |trigger| PickerButton { id: "trigger".into(), trigger, name, icon: glyph, label: if alone { SharedString::default() } else { shown }, after: None, tip: title, keys, disabled }
        };
        let model = self.model().and_then(|option| option.choices.iter().find(|choice| choice.value == option.current)).map(|choice| SharedString::from(models::label(choice).to_string()));
        let (this, option) = (cx.entity(), Rc::new(option.clone()));
        let more: Vec<Rc<ConfigOption>> = more.into_iter().map(Rc::new).collect();
        let content = move |items: Items, _: &mut Window, cx: &mut App| {
            let items = if effort {
                let line = fade(look(cx).border, 0.7);
                let head = text(div(), 400, 14., 20.).flex().flex_none().h(px(33.)).mx(px(6.)).mb(px(4.)).items_center().gap(px(16.)).border_b_1().border_color(line).text_color(look(cx).text_muted);
                items.other(head.child(div().flex_none().child(title.clone())).children(model.clone().map(|model| div().ml_auto().min_w_0().truncate().child(model))))
            } else {
                items.label(title.clone())
            };
            let items = items.items(choices(&this, &option, as_bars, cx)).min_w(px(208.)).max_w(px(320.));
            let items = if more.is_empty() { items } else { items.separator() };
            more.iter().fold(items, |items, option| {
                let value = option.choices.iter().find(|choice| choice.value == option.current).map_or(option.current.as_str(), models::label);
                let words = div()
                    .flex()
                    .flex_col()
                    .min_w_0()
                    .child(text(div(), 400, 12., 16.).truncate().text_color(look(cx).text_muted).child(SharedString::from(option.name.clone())))
                    .child(div().truncate().child(SharedString::from(value.to_string())));
                let item = Item::new(format!("{}: {value}", option.name)).py(px(4.)).child(words);
                let (this, option) = (this.clone(), option.clone());
                items.submenu(item, move |items, _, cx| items.items(choices(&this, &option, false, cx)).max_w(px(288.)))
            })
        };
        let changed = cx.entity().downgrade();
        let menu = Menu::new(("picker", at)).slides().trigger(button).content(content).side(Side::Top).align(Align::Start).offset(8.).disabled(self.session.disabled).on_change(move |open, _, cx| {
            let _ = changed.update(cx, |this, cx| {
                if effort {
                    (this.effort, this.by_command) = (open, false);
                }
                if !open {
                    cx.emit(PickerEvent::Back);
                }
                cx.notify();
            });
        });
        let menu = if effort { menu.open(self.effort).starts_chosen(self.by_command) } else { menu };
        menu.into_any_element()
    }

    fn agent_menu(&self, agents: Vec<Harness>, cx: &mut Context<Self>) -> AnyElement {
        let (current, compact) = (self.session.agent.join(" "), self.session.compact);
        let shown = SharedString::from(agents.iter().find(|agent| agent.command.join(" ") == current).map(|agent| agent.name.clone()).unwrap_or_default());
        let (title, disabled, this) = (tr("Agent", cx), self.session.disabled, cx.entity());
        let heading = title.clone();
        Menu::new("agent")
            .slides()
            .trigger(move |trigger| PickerButton {
                id: "trigger".into(),
                trigger,
                name: format!("{title}: {shown}").into(),
                icon: compact.then(|| icon("bot", 14.).into_any_element()),
                label: if compact { SharedString::default() } else { shown },
                after: None,
                tip: title,
                keys: None,
                disabled,
            })
            .content(move |items, _, _| {
                let rows = agents.iter().map(|agent| {
                    let (this, command) = (this.clone(), agent.command.join(" "));
                    Item::new(agent.name.clone()).chosen(command == current).on_select(move |_, cx| {
                        this.update(cx, |this, cx| {
                            if command != this.session.agent.join(" ") {
                                cx.emit(PickerEvent::Agent(command.clone()));
                            }
                            cx.notify();
                        })
                    })
                });
                items.label(heading.clone()).items(rows.collect::<Vec<_>>()).min_w(px(192.))
            })
            .side(Side::Top)
            .offset(8.)
            .disabled(self.session.disabled)
            .into_any_element()
    }
}

/// The rows of a picker's choices.
fn choices(this: &Entity<Pickers>, option: &Rc<ConfigOption>, as_bars: bool, cx: &App) -> Vec<Item> {
    let row = |choice: &Choice| {
        let (name, checked) = (SharedString::from(models::label(choice).to_string()), choice.value == option.current);
        let default = choice.description == "Default";
        let more = SharedString::from(if default { String::new() } else { choice.description.clone() });
        let words = div()
            .flex()
            .flex_1()
            .min_w_0()
            .items_center()
            .gap(px(10.))
            .when(as_bars, |words| words.children(bars(&option.choices, &choice.value)))
            .child(two_lines(name.clone(), more.clone(), cx))
            .when(default && !checked, |words| words.child(text(div(), 400, 12., 16.).flex_none().ml_auto().mr(px(-20.)).text_color(look(cx).text_muted).child(tr("Default", cx))));
        let (this, option, picked) = (this.clone(), option.clone(), choice.value.clone());
        let item = Item::new(name).value(choice.value.clone()).chosen(checked);
        let item = if more.is_empty() { item } else { item.py(px(6.)) };
        item.child(words).on_select(move |_, cx| this.update(cx, |this, cx| this.choose(&option, &picked, cx)))
    };
    option.choices.iter().map(row).collect()
}

impl Render for Pickers {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let agents = self.harnesses();
        let mut pickers = Vec::from_iter((!agents.is_empty()).then(|| self.agent_menu(agents, cx)));
        let config = self.session.config.clone();
        let find = |category: &str| config.iter().position(|option| option.category == category);
        let (model, effort, mode) = (find("model"), find("thought_level"), find("mode"));
        // The speed is chosen under the models.
        let speed = model.and_then(|_| config.iter().position(is_speed));
        let others: Vec<usize> = (0..config.len()).filter(|at| ![model, effort, mode, speed].contains(&Some(*at))).collect();
        pickers.extend(model.map(|at| self.model_menu(&config[at], speed.map(|at| &config[at]), window, cx)));
        // What else the agent offers stands under the reasoning, or by itself for a model that has none.
        if let Some(at) = effort {
            pickers.push(self.select(at, &config[at], others.iter().map(|at| config[*at].clone()).collect(), cx));
        }
        pickers.extend(mode.map(|at| self.select(at, &config[at], Vec::new(), cx)));
        if effort.is_none() {
            pickers.extend(others.iter().map(|at| self.select(*at, &config[*at], Vec::new(), cx)));
        }
        div().flex().min_w_0().items_center().gap(px(2.)).children(pickers)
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
    fn a_provider_without_a_mark_has_none() {
        assert_eq!((brand_of("claude-work"), brand_of("codex"), brand_of("elsewhere")), (Some("claude"), Some("openai"), None));
    }
}
