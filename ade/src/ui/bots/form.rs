//! The form a bot's profile is made and changed in, and what a new one can start from (`bots-form.tsx`).

use std::rc::Rc;
use std::time::Duration;

use ade_core::bots::{Access, Bot, BotState, Notify};
use ade_core::event::ConfigOption;
use ade_host::bots::{BotChange, View, bots_draft, bots_options, bots_shared};
use ade_host::ipc::{AgentChoice, agents_on_path};
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, Div, Entity, Focusable as _, Role, SharedString, Stateful, Subscription, Task, Toggled, Window, div};

use super::faces::{inset, radial};
use super::figure::{Figure, react};
use super::figures::{Drawing, FigureColor, avatar_of, figure_of, tint};
use super::model::{BotStatus, folder_name, group_names};
use super::motion::Move;
use super::parts::*;
use super::templates::templates;
use crate::look::page::{px, text};
use crate::look::{fade, look, mix_srgb, radius};
use crate::query::{self, Held};
use crate::ui::data;
use crate::ui::kit::button::{Button, Variant};
use crate::ui::kit::checkbox::Checkbox;
use crate::ui::kit::input::Input;
use crate::ui::kit::switch::Switch;
use crate::ui::kit::textarea::{Textarea, TextareaState};
use crate::ui::kit::tooltip;
use crate::ui::nav::BotPlace;

/// The groups of tools a bot can have.
const GROUPS: [(&str, &str); 4] = [("sessions", "Sessions"), ("issues", "Issues"), ("pull_requests", "Pull requests and CI"), ("computer", "Its browser and device")];
/// Asking for the pickers starts the agent, so what is typed is not asked about letter by letter.
const SETTLED: Duration = Duration::from_millis(500);
/// The most a limit can be.
const MOST: u64 = 1_000_000_000;
/// The figure's id, which no bot has: the one in the form answers a choice.
const SHOWN: &str = "form";

/// One of the agent's own pickers for the sessions the bot starts.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Picker {
    Model,
    Effort,
    Mode,
}

impl Picker {
    const ALL: [Picker; 3] = [Picker::Model, Picker::Effort, Picker::Mode];

    /// Its id, the category the agent has it under, and its name.
    fn names(self) -> (&'static str, &'static str, &'static str) {
        match self {
            Picker::Model => ("model", "model", "Model"),
            Picker::Effort => ("effort", "thought_level", "Thinking"),
            Picker::Mode => ("mode", "mode", "Permissions"),
        }
    }

    fn of(self, bot: &mut Bot) -> &mut String {
        match self {
            Picker::Model => &mut bot.model,
            Picker::Effort => &mut bot.effort,
            Picker::Mode => &mut bot.mode,
        }
    }
}

/// `FULL_ACCESS`: a mode in which an agent asks for nothing.
fn full_access(mode: &str) -> bool {
    matches!(mode.to_lowercase().as_str(), "full" | "full access" | "full-access" | "fullaccess" | "bypasspermissions" | "yolo")
}

/// The names in a text, apart at commas and lines.
fn names(text: &str) -> Vec<String> {
    text.split(['\n', ',']).map(str::trim).filter(|name| !name.is_empty()).map(str::to_string).collect()
}

/// A limit as it is typed: the digits alone; nothing and 0 are no limit.
fn limit(text: &str, most: u64) -> u64 {
    let digits: String = text.chars().filter(char::is_ascii_digit).collect();
    if digits.is_empty() { 0 } else { digits.parse().unwrap_or(MOST).min(most) }
}

/// Any figure, for a new bot; never 0, which lets the host pick one.
fn any_avatar() -> u32 {
    use std::hash::{BuildHasher as _, Hasher as _};
    // The page is held against the web's, which draws the first one there too.
    #[cfg(feature = "driver")]
    if std::env::var_os("ADE_PIECE").is_some() {
        return 1;
    }
    let chance = std::hash::RandomState::new().build_hasher().finish();
    1 + (chance % (Drawing::ALL.len() * FigureColor::ALL.len()) as u64) as u32
}

/// What the agent's pickers were asked with.
type Asked = (Vec<String>, String, String);

pub struct BotForm {
    ctx: Ctx,
    /// The bot that is changed, None for a new one.
    saved: Option<Bot>,
    /// Made once: a change that comes in meanwhile must not take the typed text away.
    bot: Bot,
    /// The user chose the figure, so no template changes it.
    picked: bool,
    /// The figure under the pointer, tried on.
    tried: Option<u32>,
    pub(super) name: Entity<InputState>,
    role: Entity<InputState>,
    instructions: Entity<TextareaState>,
    wish: Entity<TextareaState>,
    group: Entity<InputState>,
    account: Entity<InputState>,
    skills: Entity<InputState>,
    /// The pickers as fields, for an agent that does not list what it has.
    typed: [Entity<InputState>; 3],
    at_once: Entity<InputState>,
    daily_tokens: Entity<InputState>,
    daily_cost: Entity<InputState>,
    agents: Held<Vec<AgentChoice>>,
    projects: Held<Vec<ade_host::projects::ProjectEntry>>,
    devices: Held<ade_host::devices::model::DeviceState>,
    shared: Option<(String, Held<Vec<Bot>>, Subscription)>,
    options: (Asked, Held<Vec<ConfigOption>>, Subscription),
    /// The pickers of the last answer, while the next is on its way.
    offered: Option<Rc<Vec<ConfigOption>>>,
    settles: Option<Task<()>>,
    _changes: Vec<Subscription>,
}

/// Which text a field of the form changes in the bot, as it is typed.
type Change = fn(&mut Bot, String);

impl BotForm {
    pub fn new(id: Option<String>, project: Option<String>, window: &mut Window, cx: &mut Context<BotForm>) -> BotForm {
        let ctx = Ctx::new(cx);
        let saved = ctx.view(cx).and_then(|view| view.bots.iter().find(|bot| Some(&bot.id) == id.as_ref()).cloned());
        let bot = saved.clone().unwrap_or_else(|| Bot { project: project.unwrap_or_default(), avatar: any_avatar(), ..super::new_bot() });
        query::refresh_on("device-state", "devices", cx);
        let agents = query::fresh("agents-on-path", |app| async move { agents_on_path(app.state()).await }, cx);
        let (projects, devices) = (data::projects(cx), query::query("devices", ade_host::devices::device_state, cx));
        let mut _changes = vec![query::watch(&agents, cx), query::watch(&projects, cx), query::watch(&devices, cx)];

        let mut typed = |value: String, hint: &'static str, most: usize, change: Change, window: &mut Window, cx: &mut Context<BotForm>| {
            let field = cx.new(|cx| InputState::new(window, cx).placeholder(hint).default_value(value).validate(move |text, _| text.encode_utf16().count() <= most));
            _changes.push(cx.subscribe_in(&field, window, move |form, field, event: &InputEvent, window, cx| match event {
                InputEvent::Change => {
                    change(&mut form.bot, field.read(cx).value().to_string());
                    form.settle(cx);
                    cx.notify();
                }
                InputEvent::PressEnter { .. } => form.save(window, cx),
                _ => cx.notify(),
            }));
            field
        };
        const ANY: usize = usize::MAX;
        let count = |value: u64| if value == 0 { String::new() } else { value.to_string() };
        let name = typed(bot.name.clone(), "", 60, |bot, text| bot.name = text, window, cx);
        let role = typed(bot.role.clone(), "Fixes what breaks", ANY, |bot, text| bot.role = text, window, cx);
        let group = typed(bot.group.clone(), "", ANY, |bot, text| bot.group = text, window, cx);
        let account = typed(bot.account.clone(), "", ANY, |bot, text| bot.account = text, window, cx);
        let skills = typed(bot.skills.join(", "), "", ANY, |bot, text| bot.skills = names(&text), window, cx);
        let model = typed(bot.model.clone(), "", ANY, |bot, text| bot.model = text, window, cx);
        let effort = typed(bot.effort.clone(), "", ANY, |bot, text| bot.effort = text, window, cx);
        let mode = typed(bot.mode.clone(), "", ANY, |bot, text| bot.mode = text, window, cx);
        let at_once = typed(count(bot.at_once.into()), "No limit", ANY, |bot, text| bot.at_once = limit(&text, 99) as u32, window, cx);
        let daily_tokens = typed(count(bot.daily_tokens), "No limit", ANY, |bot, text| bot.daily_tokens = limit(&text, MOST), window, cx);
        let daily_cost = typed(if bot.daily_cost > 0. { bot.daily_cost.to_string() } else { String::new() }, "No limit", ANY, |bot, text| bot.daily_cost = limit(&text, MOST) as f64, window, cx);

        let (instructions, wish) = (
            area(bot.instructions.clone(), 8, window, cx),
            cx.new(|cx| TextareaState::new(window, cx).rows(2).placeholder("Every morning check the failing tests and open an issue for each new one.")),
        );
        _changes.push(cx.observe(&wish, |_, _, cx| cx.notify()));
        let options = ask((bot.command.clone(), bot.account.clone(), bot.model.clone()), cx);
        let mut form = BotForm {
            ctx,
            picked: saved.is_some(),
            saved,
            bot,
            tried: None,
            name,
            role,
            instructions,
            wish,
            group,
            account,
            skills,
            typed: [model, effort, mode],
            at_once,
            daily_tokens,
            daily_cost,
            agents,
            projects,
            devices,
            shared: None,
            options,
            offered: None,
            settles: None,
            _changes,
        };
        form.follow_project(cx);
        form
    }

    /// What the project of the bot keeps of bots, to start a new one from.
    fn follow_project(&mut self, cx: &mut Context<Self>) {
        let project = self.bot.project.clone();
        if self.saved.is_some() || project.is_empty() {
            self.shared = None;
        } else if self.shared.as_ref().is_none_or(|(of, ..)| *of != project) {
            let of = project.clone();
            let held = query::fresh(format!("shared-bots/{project}"), move |app| bots_shared(app, of.clone()), cx);
            let watched = query::watch(&held, cx);
            self.shared = Some((project, held, watched));
        }
    }

    /// Asks the agent for its pickers once what they depend on has stood for a moment.
    fn settle(&mut self, cx: &mut Context<Self>) {
        let asked = (self.bot.command.clone(), self.bot.account.clone(), self.bot.model.clone());
        if self.options.0 == asked {
            self.settles = None;
            return;
        }
        if self.options.0.0 != asked.0 {
            self.offered = None;
            self.options = ask(asked, cx);
            return;
        }
        self.settles = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SETTLED).await;
            let _ = this.update(cx, |form, cx| {
                form.options = ask(asked, cx);
                cx.notify();
            });
        }));
    }

    fn set(&mut self, change: impl FnOnce(&mut Bot), cx: &mut Context<Self>) {
        change(&mut self.bot);
        self.follow_project(cx);
        self.settle(cx);
        cx.notify();
    }

    /// Fills in what a template, a draft or a bot of the project says, and leaves the rest.
    fn fill(&mut self, from: impl FnOnce(&mut Bot), window: &mut Window, cx: &mut Context<Self>) {
        let avatar = self.bot.avatar;
        self.set(from, cx);
        if self.picked || self.bot.avatar == 0 {
            self.bot.avatar = avatar;
        }
        let bot = self.bot.clone();
        let texts = [(&self.name, bot.name), (&self.role, bot.role), (&self.group, bot.group), (&self.skills, bot.skills.join(", ")), (&self.typed[0], bot.model), (&self.typed[1], bot.effort)];
        for (field, value) in texts.map(|(field, value)| (field.clone(), value)) {
            field.update(cx, |field, cx| field.set_value(value, window, cx));
        }
        self.instructions.update(cx, |field, cx| field.set_value(bot.instructions, window, cx));
    }

    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.bot.name.trim().is_empty() || self.ctx.busy(cx) {
            return;
        }
        let bot = Bot { instructions: self.instructions.read(cx).value().to_string(), ..self.bot.clone() };
        let window = window.window_handle();
        self.ctx.acts.update(cx, |acts, cx| {
            acts.change(BotChange::Save { bot }, "Saved. The next prompt uses it.", cx, move |made, cx| {
                let _ = window.update(cx, |_, window, cx| open_bot(&made, window, cx));
            })
        });
    }

    fn draft(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (wish, command) = (self.wish.read(cx).value().to_string(), self.bot.command.clone());
        let (this, window) = (cx.weak_entity(), window.window_handle());
        self.ctx.acts.update(cx, |acts, cx| {
            acts.run(
                "draft",
                "A draft. Read it before you make the bot.",
                move |app| bots_draft(app, wish, command),
                cx,
                move |made: Bot, cx| {
                    let _ = window.update(cx, |_, window, cx| {
                        let _ = this.update(cx, |form, cx| {
                            form.fill(|bot| (bot.name, bot.role, bot.instructions) = (made.name, made.role, made.instructions), window, cx);
                        });
                    });
                },
            )
        });
    }

    fn pick(&mut self, avatar: u32, cx: &mut Context<Self>) {
        (self.tried, self.picked) = (None, true);
        self.set(|bot| bot.avatar = avatar, cx);
        react(SHOWN, Move::Cheer, cx);
    }

    /// The bot's figure, large and alive, beside every other shape and color. The pointer tries one on, a click keeps it.
    fn look(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let avatar = self.bot.avatar;
        let (drawing, color) = figure_of(avatar);
        let of = tint(avatar);
        let muted = look(cx).surface_muted;
        let shown = Figure::new(self.tried.unwrap_or(avatar), 84.).lives("form-figure", SHOWN, BotStatus::Idle, false);
        let now = pressable("another-figure", "Another figure", px(28.), window, cx)
            .flex()
            .flex_none()
            .size(px(124.))
            .items_center()
            .justify_center()
            .rounded(px(28.))
            .hover(move |button| button.bg(muted))
            .on_click(cx.listener(|form, _, _, cx| form.pick(any_avatar(), cx)))
            .child(radial(fade(of, 0.26)).absolute().inset_0())
            .child(div().relative().child(shown));
        let mut option = |next: u32, name: &'static str, on: bool, size: f32, round: f32, content: AnyElement, cx: &mut Context<Self>| {
            let option = pressable(SharedString::from(format!("look-{name}")), name, px(round), window, cx)
                .role(Role::RadioButton)
                .aria_toggled(if on { Toggled::True } else { Toggled::False })
                .flex()
                .flex_none()
                .size(px(size))
                .items_center()
                .justify_center()
                .rounded(px(round))
                .map(|option| if on { option.bg(fade(of, 0.2)).shadow(inset(of, 1.5)) } else { option.hover(move |option| option.bg(muted)) })
                .on_hover(cx.listener(move |form, over: &bool, _, cx| {
                    // Crossing to the next one hears the leave last.
                    if *over {
                        form.tried = Some(next);
                    } else if form.tried == Some(next) {
                        form.tried = None;
                    }
                    cx.notify();
                }))
                .on_click(cx.listener(move |form, _, _, cx| form.pick(next, cx)))
                .child(content);
            tooltip::tip(option, name.into()).into_any_element()
        };
        let drawings: Vec<AnyElement> = Drawing::ALL
            .into_iter()
            .map(|one| {
                let next = avatar_of(one, color);
                option(next, one.name(), one == drawing, 34., 9., Figure::new(next, 24.).into_any_element(), cx)
            })
            .collect();
        let colors: Vec<AnyElement> = FigureColor::ALL
            .into_iter()
            .map(|one| option(avatar_of(drawing, one), one.name(), one == color, 26., 13., div().size(px(16.)).rounded_full().bg(one.color()).into_any_element(), cx))
            .collect();
        let row = |id: &'static str, name: &'static str, options: Vec<AnyElement>| div().id(id).role(Role::RadioGroup).aria_label(name).flex().flex_wrap().gap(px(2.)).children(options);
        let choice = div().flex().flex_col().min_w_0().gap(px(8.)).child(row("figures", "Figure", drawings)).child(row("colors", "Color", colors));
        div().flex().items_center().gap(px(20.)).child(now).child(choice).into_any_element()
    }

    /// What a new bot can start with: a role, a wish an agent turns into a profile, or a bot the project keeps.
    fn starts(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let busy = self.ctx.busy(cx);
        let drafting = self.ctx.acts.read(cx).busy == "draft";
        let secondary = look(cx).text_secondary;
        let roles: Vec<AnyElement> = templates()
            .into_iter()
            .map(|one| {
                let words = div()
                    .flex()
                    .flex_col()
                    .min_w_0()
                    .child(text(div(), 600, 13., 17.).child(SharedString::from(one.name.clone())))
                    .child(text(div(), 400, 13., 17.).text_color(secondary).child(SharedString::from(one.role.clone())));
                let figure = Figure::new(one.avatar, 26.).lives(SharedString::from(format!("role-{}", one.name)), "", BotStatus::Idle, false);
                start(&one.name, window, cx)
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .on_click(cx.listener(move |form, _, window, cx| {
                        let one = one.clone();
                        // A template says what it differs in; the rest of the form stays.
                        form.fill(
                            |bot| {
                                (bot.name, bot.role, bot.instructions, bot.avatar) = (one.name, one.role, one.instructions, one.avatar);
                                bot.captain |= one.captain;
                                bot.worktree |= one.worktree;
                                bot.skills = one.skills;
                            },
                            window,
                            cx,
                        );
                    }))
                    .child(figure)
                    .child(words)
                    .into_any_element()
            })
            .collect();
        let can = !self.wish.read(cx).value().trim().is_empty() && !busy;
        let mut parts = vec![
            grid(roles).id("bots-roles").role(Role::Group).aria_label("Templates").into_any_element(),
            Textarea::new(&self.wish, "What should it do?").muted(look(cx).text_secondary).labelled().into_any_element(),
            div()
                .flex()
                .child(button("draft", "Write the profile for me", Variant::Secondary).disabled(!can).loading(drafting).on_click(cx.listener(|form, _, window, cx| form.draft(window, cx))))
                .into_any_element(),
        ];
        let Some((project, held, _)) = &self.shared else { return parts };
        let folder = folder_name(project).to_string();
        if let Some(kept) = held.data(cx).cloned().filter(|kept| !kept.is_empty()) {
            let bots: Vec<AnyElement> = kept
                .iter()
                .cloned()
                .map(|one| {
                    start(&one.name, window, cx)
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .child(text(div(), 600, 13., 20.).child(SharedString::from(one.name.clone())))
                        .child(text(div(), 400, 13., 20.).text_color(secondary).child(SharedString::from(one.role.clone())))
                        .on_click(cx.listener(move |form, _, window, cx| {
                            let one = one.clone();
                            form.fill(
                                |bot| {
                                    (bot.name, bot.role, bot.instructions, bot.avatar) = (one.name, one.role, one.instructions, one.avatar);
                                    (bot.captain, bot.group, bot.skills, bot.model, bot.effort, bot.worktree) = (one.captain, one.group, one.skills, one.model, one.effort, one.worktree);
                                },
                                window,
                                cx,
                            );
                        }))
                        .into_any_element()
                })
                .collect();
            let note = format!("Kept in {folder}. Whoever changes the repository writes these: read one before you make it.");
            parts.push(div().id("bots-kept").role(Role::Group).aria_label(format!("Bots kept in {folder}")).flex().flex_col().gap(px(8.)).child(quiet(note, cx)).child(grid(bots)).into_any_element());
        }
        if let Some(error) = held.error(cx).cloned() {
            parts.push(quiet(error, cx).id("kept-failed").role(Role::Alert).into_any_element());
        }
        parts
    }

    /// The agent's own pickers for the sessions this bot starts. A name can be typed when the agent does not list them.
    fn pickers(&mut self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let held = &self.options.1;
        if let Some(offered) = held.data(cx) {
            self.offered = Some(offered.clone());
        }
        let (loading, failed) = (held.read(cx).loading, held.error(cx).cloned());
        let offered = self.offered.clone();
        let mut parts = Vec::new();
        for (at, picker) in Picker::ALL.into_iter().enumerate() {
            let (id, category, label) = picker.names();
            let option = offered.iter().flat_map(|offered| offered.iter()).find(|option| option.category == category && !option.choices.is_empty());
            let value = picker.of(&mut self.bot).clone();
            if option.is_none() && offered.is_some() && failed.is_none() && value.is_empty() {
                continue;
            }
            if option.is_none() && (offered.is_some() || failed.is_some()) {
                parts.push(Input::new(&self.typed[at], label).labelled().muted(look(cx).text_secondary).description("As the agent names it. Empty for the agent's own choice.").into_any_element());
                continue;
            }
            let own = option.and_then(|option| option.choices.iter().find(|choice| choice.value == option.current)).map(|choice| choice.name.clone()).filter(|own| !own.is_empty());
            let first = own.map_or("The agent's own".to_string(), |own| format!("The agent's own, now {own}"));
            let choices = option.iter().flat_map(|option| &option.choices).map(|choice| (choice.value.clone(), if choice.name.is_empty() { choice.value.clone() } else { choice.name.clone() }));
            let choices: Vec<(String, String)> = choices.collect();
            let this = cx.weak_entity();
            let choice = Choice::new(id, label, value).options([(String::new(), first)]).options(choices).disabled(option.is_none()).on_change(move |next, window, cx| {
                let _ = this.update(cx, |form, cx| {
                    form.typed[at].update(cx, |field, cx| field.set_value(next.clone(), window, cx));
                    form.set(
                        |bot| {
                            *picker.of(bot) = next;
                            // Another model has other levels.
                            if picker == Picker::Model {
                                bot.effort.clear();
                            }
                        },
                        cx,
                    );
                });
            });
            parts.push(choice.into_any_element());
        }
        if loading {
            parts.push(quiet("Asking the agent for its models…", cx).id("pickers-loading").role(Role::Status).into_any_element());
        }
        if let Some(error) = failed {
            parts.push(quiet(error, cx).id("pickers-failed").role(Role::Alert).into_any_element());
        }
        if full_access(&self.bot.mode) {
            let look = look(cx);
            let warning = text(div(), 400, 13., 20.).p(px(4.)).pl(px(12.)).rounded(radius::LG).bg(look.surface_muted).text_color(mix_srgb(look.danger, 0.8, look.foreground));
            parts.push(warning.child("Its new sessions run every command without asking you, also when an issue or a message started them.").into_any_element());
        }
        parts
    }

    /// The names of the groups there are, under the field while it is typed in.
    fn group_field(&mut self, view: &View, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let typed = self.bot.group.to_lowercase();
        let focused = self.group.focus_handle(cx).is_focused(window);
        let found: Vec<String> = group_names(&view.bots).into_iter().filter(|name| focused && name.to_lowercase().contains(&typed) && *name != self.bot.group).take(8).collect();
        let look = look(cx);
        let (border, raised, muted) = (look.border, look.surface_raised, look.surface_muted);
        let list = (!found.is_empty()).then(|| {
            let names = found.into_iter().map(|name| {
                let words = SharedString::from(name.clone());
                div()
                    .id(words.clone())
                    .role(Role::ListBoxOption)
                    .aria_label(words.clone())
                    .px(px(8.))
                    .py(px(4.))
                    .rounded(px(5.))
                    .hover(move |row| row.bg(muted))
                    // Before the field loses the focus, and the list with it.
                    .on_mouse_down(
                        gpui_kit::MouseButton::Left,
                        cx.listener(move |form, _, window, cx| {
                            cx.stop_propagation();
                            window.prevent_default();
                            form.group.update(cx, |field, cx| field.set_value(name.clone(), window, cx));
                            form.set(|bot| bot.group = name.clone(), cx);
                        }),
                    )
                    .child(words)
            });
            let list = div().id("bots-groups").role(Role::ListBox).aria_label("Groups").w(px(240.)).p(px(4.)).rounded(radius::LG).border_1().border_color(border).bg(raised).occlude().children(names);
            div().absolute().top(px(60.)).left_0().child(gpui_kit::deferred(list).with_priority(1))
        });
        let field = Input::new(&self.group, "Group").labelled().muted(look.text_secondary).description("Its heading in the panel. Without one it stands right under the captains.");
        div().relative().child(field).children(list).into_any_element()
    }

    fn place(&mut self, view: &Rc<View>, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let of = if self.bot.captain {
            let team: Vec<AnyElement> = view
                .bots
                .iter()
                .filter(|one| one.id != self.bot.id && one.state != BotState::Archived)
                .map(|one| {
                    let id = one.id.clone();
                    Checkbox::new(SharedString::from(format!("team-{id}")), self.bot.team.contains(&id))
                        .label(one.name.clone())
                        .on_change(cx.processor(move |form: &mut BotForm, on: bool, _, cx| {
                            form.set(
                                |bot| {
                                    bot.team.retain(|member| *member != id);
                                    if on {
                                        bot.team.push(id.clone());
                                    }
                                },
                                cx,
                            )
                        }))
                        .into_any_element()
                })
                .collect();
            checks("bots-team", "Team").child(quiet("Whom it may hand work to:", cx)).children(team).into_any_element()
        } else {
            self.group_field(view, window, cx)
        };
        let known: Vec<(String, String)> = self.projects.data(cx).iter().flat_map(|projects| projects.iter()).map(|one| (one.path.clone(), one.name.clone())).collect();
        let this = cx.weak_entity();
        let project = Choice::new("project", "Project", &self.bot.project).options([("", "None: a folder of its own")]).options(known).on_change(move |project, _, cx| {
            let _ = this.update(cx, |form, cx| form.set(|bot| bot.project = project, cx));
        });
        let folder = Button::new("choose-folder").variant(Variant::Secondary).label("Choose a folder…").on_click(cx.listener(|form, _, window, cx| {
            let (this, caller) = (cx.weak_entity(), crate::host::caller(window, cx));
            let from = Some(form.bot.project.clone()).filter(|project| !project.is_empty());
            form.ctx.acts.update(cx, |acts, cx| {
                acts.run(
                    "run",
                    "",
                    move |_| ade_host::folder_dialog::project_pick_folder(caller, from),
                    cx,
                    move |path: Option<String>, cx| {
                        let Some(path) = path else { return };
                        let _ = this.update(cx, |form, cx| form.set(|bot| bot.project = path, cx));
                    },
                )
            });
        }));
        fieldset("Place")
            .child(Switch::new("captain", self.bot.captain).label("Captain").on_change(cx.processor(|form: &mut BotForm, on: bool, _, cx| form.set(|bot| bot.captain = on, cx))))
            .child(of)
            .child(div().flex().items_end().gap(px(8.)).child(project.flex_1()).child(folder))
            .into_any_element()
    }

    fn agent(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let command = |command: &[String]| if command.is_empty() { String::new() } else { serde_json::to_string(command).unwrap_or_default() };
        let found: Vec<(String, String)> = self.agents.data(cx).iter().flat_map(|agents| agents.iter()).map(|one| (command(&one.command), one.name.clone())).collect();
        let this = cx.weak_entity();
        let agent = Choice::new("agent", "Agent", command(&self.bot.command)).options([("", "Agent")]).options(found).on_change(move |next, window, cx| {
            let _ = this.update(cx, |form, cx| {
                for field in form.typed.clone() {
                    field.update(cx, |field, cx| field.set_value("", window, cx));
                }
                form.set(
                    |bot| {
                        bot.command = serde_json::from_str(&next).unwrap_or_default();
                        // Another agent has other models and modes.
                        (bot.model, bot.effort, bot.mode) = Default::default();
                    },
                    cx,
                );
            });
        });
        let pickers = self.pickers(cx);
        fieldset("Agent")
            .child(agent)
            .child(quiet("A bot needs an agent that speaks ACP on this computer.", cx))
            .children(pickers)
            .child(Input::new(&self.account, "Agent account").labelled().muted(look(cx).text_secondary).description("The account its sessions sign in with. A clone starts without it."))
            .child(Input::new(&self.skills, "Skills").labelled().muted(look(cx).text_secondary).description("Names, separated by commas, it should use when they fit."))
            .into_any_element()
    }

    fn work(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let looks = self.bot.look_every > 0;
        let this = cx.weak_entity();
        let every = Choice::new("look-every", "Looks for work on its own", self.bot.look_every.to_string())
            .options([("0", "Never"), ("1", "Every hour"), ("4", "Every 4 hours"), ("24", "Every day")])
            .on_change(move |hours, _, cx| {
                let _ = this.update(cx, |form, cx| form.set(|bot| bot.look_every = hours.parse().unwrap_or(0), cx));
            });
        let this = cx.weak_entity();
        let notify = match self.bot.notify {
            Notify::All => "all",
            Notify::Needed => "needed",
            Notify::None => "none",
        };
        let notify = Choice::new("notify", "System notifications", notify)
            .options([("all", "When it needs you and when a job ends"), ("needed", "Only when it needs you or fails"), ("none", "None")])
            .on_change(move |next, _, cx| {
                let next = match next.as_str() {
                    "needed" => Notify::Needed,
                    "none" => Notify::None,
                    _ => Notify::All,
                };
                let _ = this.update(cx, |form, cx| form.set(|bot| bot.notify = next, cx));
            });
        let warns = if looks && self.bot.look_starts {
            "Up to three jobs a look start by themselves, with the permissions above. What an issue or a page says can lead to one."
        } else {
            "It offers what it finds in the Inbox and starts nothing without your yes."
        };
        fieldset("Work")
            .child(
                Switch::new("worktree", self.bot.worktree)
                    .label("New work in a worktree of its own")
                    .on_change(cx.processor(|form: &mut BotForm, on: bool, _, cx| form.set(|bot| bot.worktree = on, cx))),
            )
            .child(quiet("In a project with a repository. What it does stays apart from your checkout and from other bots.", cx))
            .child(every)
            .when(looks, |work| {
                work.child(
                    Switch::new("look-starts", self.bot.look_starts)
                        .label("Start what it finds without asking")
                        .on_change(cx.processor(|form: &mut BotForm, on: bool, _, cx| form.set(|bot| bot.look_starts = on, cx))),
                )
            })
            .child(quiet(format!("{warns} Each look uses tokens."), cx))
            .child(Input::new(&self.at_once, "Jobs at once").labelled().muted(look(cx).text_secondary).description("More wait in the queue."))
            .child(
                Input::new(&self.daily_tokens, "Tokens in 24 hours")
                    .labelled()
                    .muted(look(cx).text_secondary)
                    .description("Once its jobs used them, the next one waits. A scheduled run is reported as failed."),
            )
            .child(
                Input::new(&self.daily_cost, "Dollars in 24 hours")
                    .labelled()
                    .muted(look(cx).text_secondary)
                    .description("Counts what the agent prices its requests at. One that names no price is not held back by it."),
            )
            .child(notify)
            .into_any_element()
    }

    fn access(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let this = cx.weak_entity();
        let access = match self.bot.access {
            Access::None => "none",
            Access::Read => "read",
            Access::Operate => "operate",
        };
        let choice = Choice::new("access", "What its tools may do", access)
            .options([("none", "Nothing: talk and work in its own session"), ("read", "Read only"), ("operate", "Read and change")])
            .on_change(move |next, _, cx| {
                let next = match next.as_str() {
                    "read" => Access::Read,
                    "operate" => Access::Operate,
                    _ => Access::None,
                };
                let _ = this.update(cx, |form, cx| form.set(|bot| bot.access = next, cx));
            });
        let tools = (self.bot.access != Access::None).then(|| {
            let boxes: Vec<AnyElement> = GROUPS
                .into_iter()
                .map(|(group, label)| {
                    let on = self.bot.tools.is_empty() || self.bot.tools.iter().any(|one| one == group);
                    Checkbox::new(SharedString::from(format!("tools-{group}")), on)
                        .label(label)
                        .on_change(cx.processor(move |form: &mut BotForm, on: bool, _, cx| form.set(|bot| allow(&mut bot.tools, group, on), cx)))
                        .into_any_element()
                })
                .collect();
            checks("bots-tools", "Tools").children(boxes)
        });
        fieldset("Access")
            .child(choice)
            .children(tools)
            .child(quiet("Merging, an approving review and anything the host asks to confirm always wait for you in the Inbox, for one commit.", cx))
            .into_any_element()
    }

    fn computer(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let state = self.devices.data(cx).cloned();
        let none = if state.as_ref().is_some_and(|state| state.enabled) { "None" } else { "None. Turn devices on in Settings → Devices" };
        let devices: Vec<(String, String)> = state
            .iter()
            .flat_map(|state| state.devices.iter().map(move |device| (state, device)))
            .map(|(state, device)| {
                let host = state.hosts.iter().find(|one| one.id == device.host).map_or("this computer", |host| &host.label);
                (format!("{}\n{}", device.host, device.id), format!("{}, {host}", device.name))
            })
            .collect();
        let computer = &self.bot.computer;
        let value = if computer.device.is_empty() { String::new() } else { format!("{}\n{}", computer.host, computer.device) };
        let this = cx.weak_entity();
        let choice = Choice::new("device", "Device", value).options([("", none)]).options(devices).on_change(move |next, _, cx| {
            let (host, device) = next.split_once('\n').unwrap_or_default();
            let _ = this.update(cx, |form, cx| form.set(|bot| (bot.computer.host, bot.computer.device) = (host.into(), device.into()), cx));
        });
        fieldset("Computer").child(choice).child(quiet("Its browser is always its own, with sign-ins no other bot and no tab of yours sees.", cx)).into_any_element()
    }
}

/// Takes a group of tools in or out. An empty list means every group, so the last one cannot be taken this way.
fn allow(tools: &mut Vec<String>, group: &str, on: bool) {
    let mut next: Vec<String> = if tools.is_empty() { GROUPS.map(|(group, _)| group.to_string()).to_vec() } else { tools.clone() };
    next.retain(|one| one != group);
    if on {
        next.push(group.into());
    }
    if !next.is_empty() {
        *tools = if next.len() == GROUPS.len() { Vec::new() } else { next };
    }
}

fn ask(asked: Asked, cx: &mut Context<BotForm>) -> (Asked, Held<Vec<ConfigOption>>, Subscription) {
    let (command, account, model) = asked.clone();
    let key = format!("agent-options/{}", serde_json::to_string(&asked).unwrap_or_default());
    let held = query::query(key, move |app| bots_options(app, command.clone(), account.clone(), model.clone()), cx).fresh_for(Duration::from_secs(300), cx);
    let watched = query::watch(&held, cx);
    (asked, held, watched)
}

/// `fieldset` with its legend, 40rem wide at most.
pub fn fieldset(legend: &'static str) -> Stateful<Div> {
    let of = div().id(legend).role(Role::Group).aria_label(legend).flex().flex_col().flex_none().w_full().max_w(px(640.)).gap(px(12.));
    // The legend stands apart from the gaps: 8 px, and no 12 after it.
    if legend.is_empty() { of } else { of.child(div().mb(px(-4.)).font_weight(gpui_kit::FontWeight(600.)).child(legend)) }
}

/// `.bots-checks`.
pub fn checks(id: &'static str, name: &'static str) -> Stateful<Div> {
    div().id(id).role(Role::Group).aria_label(name).flex().flex_col().gap(px(8.))
}

/// `repeat(auto-fill, minmax(180px, 1fr))`: at 40rem, the widest a form is, three stand side by side.
fn grid(starts: Vec<AnyElement>) -> Div {
    // shortcut: a basis of 180 px that grows; a last line with fewer grows more than the web's empty columns let it.
    div().flex().flex_wrap().gap(px(8.)).children(starts.into_iter().map(|start| div().flex().flex_col().flex_grow_1().flex_shrink_1().flex_basis(px(180.)).max_w(px(208.)).child(start)))
}

/// `.bots-starts button`.
fn start(name: &str, window: &mut Window, cx: &mut App) -> Stateful<Div> {
    let (border, muted) = (look(cx).border, look(cx).surface_muted);
    pressable(SharedString::from(format!("start-{name}")), name.to_string(), px(8.), window, cx)
        .flex_1()
        .px(px(10.))
        .py(px(8.))
        .border_1()
        .border_color(border)
        .rounded(px(8.))
        .hover(move |start| start.bg(muted))
}

impl Render for BotForm {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(view) = self.ctx.view(cx) else { return div().into_any_element() };
        let title = self.saved.as_ref().map_or("New bot".to_string(), |saved| format!("Edit {}", saved.name));
        let saving = self.ctx.acts.read(cx).busy == "save";
        let figure = self.look(window, cx);
        let starts = if self.saved.is_none() { self.starts(window, cx) } else { Vec::new() };
        let place = self.place(&view, window, cx);
        let back = self.saved.as_ref().map(|saved| saved.id.clone());
        let options = is_unfolded("more-options", window, cx).then(|| [self.agent(cx), self.work(cx), self.access(cx), self.computer(cx)]);
        let more = details("more-options", "More options", 20., window, cx, move |_, _| div().flex().flex_col().gap(px(20.)).children(options.into_iter().flatten()).into_any_element());
        let pair = div()
            .flex()
            .flex_wrap()
            .gap(px(12.))
            .child(div().flex_1().flex_basis(px(200.)).min_w(px(200.)).child(Input::new(&self.name, "Name").muted(look(cx).text_secondary).labelled()))
            .child(div().flex_1().flex_basis(px(200.)).min_w(px(200.)).child(Input::new(&self.role, "Role").muted(look(cx).text_secondary).labelled()));
        let form = div()
            .id("bot-form")
            .role(Role::Form)
            .flex()
            .flex_col()
            .flex_none()
            .gap(px(20.))
            .pb(px(32.))
            .child(fieldset("Profile").child(figure).child(pair))
            .child(
                fieldset("Job")
                    .children(starts)
                    .child(Textarea::new(&self.instructions, "Instructions").labelled().muted(look(cx).text_secondary).description("Sent with the first prompt of every session, with its memory.")),
            )
            .child(place)
            .child(more)
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(px(8.))
                    .child(
                        Button::new("cancel").variant(Variant::Ghost).label("Cancel").on_click(move |_, window, cx| go(back.clone().map_or(BotPlace::Inbox, |id| BotPlace::Bot(id, None)), window, cx)),
                    )
                    .child(
                        Button::new("save")
                            .variant(Variant::Primary)
                            .label(if self.saved.is_some() { "Save" } else { "Make the bot" })
                            .disabled(self.bot.name.trim().is_empty())
                            .loading(saving)
                            .on_click(cx.listener(|form, _, window, cx| form.save(window, cx))),
                    ),
            );
        let import = self.saved.is_none().then(|| button("import", "Import from Grok Bot", Variant::Secondary).on_click(|_, window, cx| go(BotPlace::Import(String::new()), window, cx)));
        page("bots-form", title.clone())
            .child(page_head(title, "Its conversations keep their history whatever you change here.", cx).children(import))
            .children(notices(&self.ctx.acts, cx))
            .child(scroll("bots-form-scroll").child(form))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_limit_is_its_digits_and_nothing_is_none() {
        assert_eq!([limit("", 99), limit("0", 99), limit("1 200", MOST), limit("250", 99), limit("99999999999999999999999", MOST)], [0, 0, 1200, 99, MOST]);
    }

    #[test]
    fn the_last_group_of_tools_stays_and_all_of_them_are_an_empty_list() {
        let mut tools = Vec::new();
        allow(&mut tools, "issues", false);
        assert_eq!(tools, ["sessions", "pull_requests", "computer"]);
        allow(&mut tools, "issues", true);
        assert!(tools.is_empty());
        let mut last = vec!["computer".to_string()];
        allow(&mut last, "computer", false);
        assert_eq!(last, ["computer"]);
    }

    #[test]
    fn a_mode_that_asks_for_nothing_is_known_by_any_of_its_names() {
        assert!(["full access", "Full-Access", "full", "bypassPermissions", "YOLO"].into_iter().all(full_access));
        assert!(!["", "auto", "fully", "ask"].into_iter().any(full_access));
    }

    #[test]
    fn names_are_apart_at_commas_and_lines() {
        assert_eq!(names(" a, b\nc ,, "), ["a", "b", "c"]);
    }
}
