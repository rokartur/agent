//! The welcome page's agents (`onboarding-agents.tsx`): the headline with Set up all, Agent and Antigravity, and, when
//! every provider is offered, the others on this computer and Add more agents. The agent Set up has open lists its
//! numbered steps, with one main action on the current one.

use ade_host::onboarding::{self as host_side, AuthFlow, AuthInput, AuthInteraction, AuthPhase, CredentialField, CredentialValue, InstallPhase};
use ade_host::providers::ProviderEntry;
use gpui_kit::component::input::InputEvent;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, ClickEvent, ClipboardItem, Context, Div, ElementId, Entity, Role, SharedString, Stateful, Subscription, Transformation, Window, div, percentage, px};

use super::model::{Agent, AgentState, AgentStep, Groups, SetupStep, SignInStatus, agent_steps, auth_text, headline, installing};
use super::setup::{Setup, all_queued, to_set_up};
use crate::host;
use crate::look::{fade, look, mono_family, radius, text};
use crate::ui::environments::parts::{code, kept_focus, sm, small, status, words, xs};
use crate::ui::icons::{brand, icon};
use crate::ui::kit::button::{Button, Size, Variant};
use crate::ui::kit::input::{Input, InputContentType, InputState};
use crate::ui::kit::label::Label;
use crate::ui::kit::scroll_area::ScrollArea;
use crate::ui::kit::{focus_ring, focus_visible, tabular};
use crate::ui::providers as provider_views;

const DOWNLOADS: &str = "Downloads the official CLI from Google, which needs 1.25 GiB of free space";
const UNOPENED: &str = "Could not open the sign-in page. Copy the link and open it in your browser.";
const THE_PAGE: &str = "the sign-in page";
/// The installer's output shown under a failed install.
const OUTPUT_LINES: usize = 12;
const MAX_INPUT: usize = 16_384;

/// Agent downloads Antigravity itself, so it has no command to show.
fn install_command(agent: &Agent) -> &str {
    if agent.id() == "antigravity" { "" } else { agent.entry.install.trim() }
}

/// The brand mark of a provider, from `assets/brands`.
pub fn brand_of(id: &str) -> Option<&'static str> {
    Some(match id {
        "codex" | "codex-terminal" => "openai",
        "claudeAgent" | "claude-terminal" => "claude",
        "cursor" => "cursor",
        "opencode" => "opencode",
        "gemini" => "geminicli",
        "antigravity" => "gemini",
        "qwen" => "qwen",
        "vibe" => "mistral",
        "agent" | "agent-serve" => "agent",
        _ => return None,
    })
}

/// The brand mark of a provider, else the first letter of its name in its own color.
fn mark(entry: &ProviderEntry, size: f32, cx: &App) -> AnyElement {
    if let Some(name) = brand_of(&entry.id) {
        return brand(name, size).into_any_element();
    }
    let look = look(cx);
    let accent = crate::look::color::parse(&entry.accent, &|_| None).map(crate::look::color::hsla);
    let letter: String = entry.name.chars().take(1).flat_map(char::to_uppercase).collect();
    text(div(), 500, 10., 15.)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(size))
        .rounded(radius::MD)
        .bg(fade(look.foreground, 0.1))
        .when_some(accent, |mark, accent| mark.text_color(accent).border_1().border_color(accent))
        .child(letter)
        .into_any_element()
}

/// A labelled band of the page: Agents, Projects. Its title stands beside it from 640 px on.
pub fn section(title: &'static str, window: &Window, cx: &App) -> Section {
    Section { title, wide: f32::from(window.viewport_size().width) >= 640., border: fade(look(cx).border, 0.6), children: Vec::new() }
}

#[derive(IntoElement)]
pub struct Section {
    title: &'static str,
    wide: bool,
    border: gpui_kit::Hsla,
    children: Vec<AnyElement>,
}

impl ParentElement for Section {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl RenderOnce for Section {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let title = text(div(), 400, 14., 40.).id("title").role(Role::Heading).aria_level(2).flex_none().text_color(look(cx).text_secondary).child(self.title);
        div()
            .id(self.title)
            .role(Role::Region)
            .aria_label(self.title)
            .flex()
            .map(|section| if self.wide { section.flex_row().gap(px(40.)) } else { section.flex_col() })
            .border_b_1()
            .border_color(self.border)
            .py(px(16.))
            .child(title.when(self.wide, |title| title.w(px(96.))))
            .child(div().flex_1().min_w_0().children(self.children))
    }
}

/// Rows share one icon column, so names, checkboxes and steps line up down the page.
pub fn row_icon(cx: &App) -> Div {
    div().flex().flex_none().items_center().justify_center().size(px(20.)).text_color(look(cx).text_secondary)
}

/// A quiet text button, underlined under the pointer.
pub fn inline_button(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    disabled: bool,
    click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) -> Stateful<Div> {
    let (id, label) = (id.into(), label.into());
    let focus = kept_focus(id.clone(), window, cx);
    let ring = (focus_visible(&focus, window) && !disabled).then(|| focus_ring(px(0.), 0., 1., cx));
    let foreground = look(cx).foreground;
    sm().id(id).role(Role::Button).aria_label(label.clone()).aria_disabled(disabled).relative().flex_none().text_color(look(cx).text_secondary).children(ring).child(label).map(|button| {
        if disabled {
            return button.opacity(0.5);
        }
        button.track_focus(&focus).tab_index(0).cursor_pointer().hover(move |style| style.text_color(foreground).underline()).on_click(click)
    })
}

/// One agent: its mark, name, a detail line, and what sits at the end. A compact row is one of the Add more agents grid.
fn agent_row(agent: &Agent, detail: Option<AnyElement>, trailing: Option<AnyElement>, compact: bool, cx: &App) -> Stateful<Div> {
    let name = agent.entry.name.clone();
    let line = text(div(), if compact { 400 } else { 500 }, 14., 20.).truncate().child(name.clone());
    let detail = detail.map(|detail| text(div(), 400, 12., 19.5).text_color(look(cx).text_secondary).child(detail));
    div()
        .id(SharedString::from(format!("agent-{}", agent.id())))
        .role(Role::Group)
        .aria_label(name)
        .flex()
        .items_center()
        .gap(px(12.))
        .min_h(px(if compact { 36. } else { 40. }))
        .when(!compact, |row| row.py(px(4.)))
        .child(row_icon(cx).child(mark(&agent.entry, if compact { 16. } else { 18. }, cx)))
        .child(div().flex_1().min_w_0().child(line).children(detail))
        .child(div().flex_none().children(trailing))
}

fn detail_line(line: impl Into<SharedString>) -> Option<AnyElement> {
    let line = line.into();
    (!line.is_empty()).then(|| div().line_clamp(2).child(line).into_any_element())
}

fn ready_mark(cx: &App) -> AnyElement {
    // The page set it on the baseline of a line 24 px high, over the middle.
    text(div(), 500, 12., 16.).relative().top(px(-1.5)).flex().items_center().gap(px(6.)).text_color(look(cx).success).child(icon("check", 14.)).child("Ready").into_any_element()
}

/// What the user does on the open agent's current sign-in. A new sign-in starts it over.
struct Open {
    agent: String,
    flow: Option<String>,
    /// The sign-in page was opened, or its link copied, which the agent's CLI cannot see.
    opened: bool,
    /// The link of a sign-in page that could not open, for the user to copy instead.
    unopened: Option<String>,
    copied: bool,
    error: Option<String>,
    pending: bool,
    show_command: bool,
    /// The step whose other ways to sign in are listed.
    others: Option<usize>,
    /// The code, or the fields the CLI asks for, by name.
    fields: Vec<(String, Entity<InputState>)>,
    _hears: Vec<Subscription>,
}

impl Open {
    fn new(agent: String, flow: Option<String>) -> Open {
        Open { agent, flow, opened: false, unopened: None, copied: false, error: None, pending: false, show_command: false, others: None, fields: Vec::new(), _hears: Vec::new() }
    }
}

/// The page's agents: the headline, the first-class agents, the others, and Add more agents.
pub struct Agents {
    pub setup: Entity<Setup>,
    /// Whether Add more agents is open, once the user or the finished checks have said so.
    more: Option<bool>,
    open: Option<Open>,
    _hears: Subscription,
}

type Cx<'a> = Context<'a, Agents>;

impl Agents {
    /// `arriving` is an agent to start setting up at once, such as from a chat banner's Set up.
    pub fn new(arriving: Option<String>, window: &mut Window, cx: &mut Cx) -> Agents {
        let setup = cx.new(|cx| Setup::new(arriving, window, cx));
        let hears = cx.observe(&setup, |_, _, cx| cx.notify());
        Agents { setup, more: None, open: None, _hears: hears }
    }

    fn start(&self, ids: Vec<String>, window: &mut Window, cx: &mut Cx) {
        self.setup.update(cx, |setup, cx| setup.start(&ids, window, cx));
    }

    /// Settings → Providers over the page: an agent's install line, accounts and sign-in, then back to setup.
    fn details(&self, window: &mut Window, cx: &mut App) {
        let setup = self.setup.clone();
        provider_views::show_page(move |_, cx| setup.update(cx, |setup, cx| setup.reread(cx)), window, cx);
    }

    /// One action per other agent, the same in the list and in the grid.
    fn action_for(&self, agent: &Agent, listed: bool, cx: &mut Cx) -> AnyElement {
        let (id, name, state) = (agent.id().to_string(), &agent.entry.name, agent.state());
        let action = |label: &'static str| small("action", Variant::Secondary, label).name(format!("{label}: {name}"));
        if state == AgentState::Disabled {
            let turn_on = cx.listener(move |this, _, window, cx| this.setup.update(cx, |setup, cx| setup.turn_on(&id, window, cx)));
            return action("Turn on").disabled(!listed).on_click(turn_on).into_any_element();
        }
        if agent.step() == SetupStep::TerminalSignIn {
            let sign_in = cx.listener(move |this, _, window, cx| this.setup.update(cx, |setup, cx| setup.open_terminal(&id, window, cx)));
            let button = Button::new("action").variant(Variant::Secondary).size_of(Size::Sm).icon("square-terminal", 14.).label("Sign in");
            return button.name(format!("Sign in: {name}")).on_click(sign_in).into_any_element();
        }
        let label = match state {
            AgentState::SignIn => "Sign in",
            AgentState::Attention => "Details",
            _ => "Set up",
        };
        action(label).on_click(cx.listener(|this, _, window, cx| this.details(window, cx))).into_any_element()
    }

    /// Another agent on the computer, or one to add: its state, or the action that leads on.
    fn other_row(&self, agent: &Agent, compact: bool, listed: bool, cx: &mut Cx) -> Stateful<Div> {
        let state = agent.state();
        let quiet = compact || matches!(state, AgentState::Ready | AgentState::Checking);
        let trailing = match state {
            AgentState::Ready => ready_mark(cx),
            AgentState::Checking => xs().text_color(look(cx).text_secondary).child("Checking…").into_any_element(),
            _ => self.action_for(agent, listed, cx),
        };
        agent_row(agent, detail_line(if quiet { String::new() } else { agent.row_status() }), Some(trailing), compact, cx)
    }

    /// A first-class agent that is not open: one line with a status and an action.
    fn closed_row(&self, agent: &Agent, waiting: bool, primary: bool, listed: bool, cx: &mut Cx) -> Stateful<Div> {
        let (step, ready) = (agent.step(), agent.state() == AgentState::Ready);
        let install = self.setup.read(cx).run(agent.id()).and_then(|run| run.install.clone());
        let detail = match step {
            _ if ready => auth_text(agent.status.as_ref().map(|status| &status.auth)),
            _ if installing(install.as_ref()) => "Installing…".into(),
            SetupStep::Done => agent.done_detail(),
            SetupStep::Wait => "Checking…".into(),
            SetupStep::SignIn | SetupStep::TerminalSignIn if waiting => "Installed · up next".into(),
            _ if waiting => "Up next".into(),
            _ => "Not set up".into(),
        };
        let name = &agent.entry.name;
        let trailing = match step {
            _ if ready => Some(ready_mark(cx)),
            _ if waiting => None,
            SetupStep::Wait => None,
            SetupStep::Done => {
                let details = cx.listener(|this, _, window, cx| this.details(window, cx));
                Some(small("details", Variant::Secondary, "Details").name(format!("Details: {name}")).on_click(details).into_any_element())
            }
            _ => {
                let id = agent.id().to_string();
                let command = install_command(agent);
                let tip = if command.is_empty() { DOWNLOADS.to_string() } else { format!("Runs {command}") };
                let set_up = small("set-up", if primary { Variant::Primary } else { Variant::Secondary }, "Set up")
                    .name(format!("Set up {name}"))
                    .disabled(!listed)
                    .on_click(cx.listener(move |this, _, window, cx| this.start(vec![id.clone()], window, cx)));
                Some(if step == SetupStep::Install { set_up.title(tip) } else { set_up }.into_any_element())
            }
        };
        agent_row(agent, detail_line(detail), trailing, false, cx)
    }

    /// Keeps what the user did on the sign-in that shows, and makes the fields the current step asks for.
    fn hold(&mut self, agent: &Agent, flow: Option<&AuthFlow>, step: Option<&AgentStep>, window: &mut Window, cx: &mut Cx) {
        let flow = flow.map(|flow| flow.id.clone());
        if self.open.as_ref().is_none_or(|open| open.agent != agent.id() || open.flow != flow) {
            self.open = Some(Open::new(agent.id().into(), flow));
        }
        let wanted: Vec<(String, bool, String)> = match step {
            Some(AgentStep::PasteCode { host }) => vec![(String::new(), true, format!("Code from {}", shown_host(host)))],
            Some(AgentStep::Credentials { fields }) => fields.iter().map(|field| (field.name.clone(), field.secret, String::new())).collect(),
            _ => return,
        };
        let open = self.open.as_mut().unwrap();
        if open.fields.iter().map(|(name, _)| name).eq(wanted.iter().map(|(name, ..)| name)) {
            return;
        }
        open.fields =
            wanted.into_iter().map(|(name, secret, hint)| (name, cx.new(|cx| InputState::new(window, cx).masked(secret).placeholder(hint).validate(|text, _| text.len() <= MAX_INPUT)))).collect();
        let hear = |(_, field): &(String, Entity<InputState>)| {
            cx.subscribe_in(field, window, |this: &mut Agents, _, event, window, cx| match event {
                InputEvent::PressEnter { .. } => this.submit(window, cx),
                InputEvent::Change => cx.notify(),
                _ => {}
            })
        };
        open._hears = open.fields.iter().map(hear).collect();
    }

    fn filled(&self, cx: &App) -> bool {
        self.open.as_ref().is_some_and(|open| !open.fields.is_empty() && open.fields.iter().all(|(_, field)| !field.read(cx).value().trim().is_empty()))
    }

    /// Gives the waiting sign-in the code or the key. It goes to the agent's CLI and nowhere else; the fields clear once
    /// it is sent.
    fn submit(&mut self, window: &mut Window, cx: &mut Cx) {
        if !self.filled(cx) {
            return;
        }
        let Some(open) = self.open.as_mut().filter(|open| !open.pending) else { return };
        let (Some(flow), agent) = (open.flow.clone(), open.agent.clone()) else { return };
        let mut values: Vec<CredentialValue> = open.fields.iter().map(|(name, field)| CredentialValue { name: name.clone(), value: field.read(cx).value().trim().to_string() }).collect();
        let input = if values[0].name.is_empty() { AuthInput::Code { code: values.remove(0).value } } else { AuthInput::Credentials { values } };
        (open.pending, open.error) = (true, None);
        cx.notify();
        let of = flow.clone();
        let sent = host::blocking(move |app| host_side::onboarding_auth_submit(app, flow, input), cx);
        cx.spawn_in(window, async move |this, cx| {
            let sent = sent.await;
            let _ = this.update_in(cx, |this, window, cx| {
                cx.notify();
                let Some(open) = this.open.as_mut().filter(|open| open.flow.as_ref() == Some(&of)) else { return };
                open.pending = false;
                match sent {
                    Ok(flow) => {
                        for (_, field) in &open.fields {
                            field.update(cx, |field, cx| field.set_value("", window, cx));
                        }
                        this.setup.update(cx, |setup, cx| setup.show_flow(&agent, flow, window, cx));
                    }
                    Err(error) => open.error = Some(error),
                }
            });
        })
        .detach();
    }

    /// Only the click opens the sign-in page, and only the link the host holds.
    fn open_page(&mut self, window: &mut Window, cx: &mut Cx) {
        let Some(open) = &mut self.open else { return };
        let (Some(flow), agent) = (open.flow.clone(), open.agent.clone()) else { return };
        (open.error, open.unopened, open.copied) = (None, None, false);
        cx.notify();
        let of = flow.clone();
        let opened = host::blocking(move |app| host_side::onboarding_auth_open(app, flow), cx);
        cx.spawn_in(window, async move |this, cx| {
            let opened = opened.await;
            let _ = this.update_in(cx, |this, window, cx| {
                cx.notify();
                let Some(open) = this.open.as_mut().filter(|open| open.flow.as_ref() == Some(&of)) else { return };
                match opened {
                    Ok(flow) => {
                        open.opened = true;
                        this.setup.update(cx, |setup, cx| setup.show_flow(&agent, flow, window, cx));
                    }
                    Err(_) => {
                        open.error = Some(UNOPENED.into());
                        let flow = this.setup.read(cx).run(&agent).and_then(|run| run.flow.as_ref());
                        open.unopened = match flow.and_then(|flow| flow.interaction.as_ref()) {
                            Some(AuthInteraction::Browser { url, .. }) => Some(url.clone()),
                            _ => None,
                        };
                    }
                }
            });
        })
        .detach();
    }

    fn open_again(&self, window: &mut Window, cx: &mut Cx) -> Stateful<Div> {
        let again = cx.listener(|this, _: &ClickEvent, window, cx| this.open_page(window, cx));
        inline_button("open-again", "Open again", false, again, window, cx)
    }

    /// The link of the page that did not open. Copied, it opens the page by hand, so the code step can follow.
    fn copy_link(&self, cx: &mut Cx) -> Option<Button> {
        let open = self.open.as_ref()?;
        let url = open.unopened.clone()?;
        let mark = if open.copied { "check" } else { "copy" };
        let copy = cx.listener(move |this, _: &ClickEvent, _, cx| {
            cx.write_to_clipboard(ClipboardItem::new_string(url.clone()));
            if let Some(open) = &mut this.open {
                (open.copied, open.opened) = (true, true);
            }
            cx.notify();
        });
        Some(Button::new("copy-link").variant(Variant::Secondary).size_of(Size::Sm).icon(mark, 14.).label("Copy link").on_click(copy))
    }

    /// The quiet way out of the current sign-in: the CLI's other methods, such as an API key, and a terminal.
    fn other_ways(&self, index: usize, agent: &Agent, flow: Option<&AuthFlow>, off: bool, window: &mut Window, cx: &mut Cx) -> Option<AnyElement> {
        let picked = self.setup.read(cx).run(agent.id()).and_then(|run| run.method.clone());
        let methods = flow.map_or(&[][..], |flow| &flow.methods);
        let active = picked.or_else(|| flow.map(|flow| flow.method.clone()));
        let others: Vec<_> = methods.iter().filter(|method| Some(&method.id) != active.as_ref()).cloned().collect();
        let terminal = agent.entry.can_login;
        if others.is_empty() && !terminal {
            return None;
        }
        if self.open.as_ref()?.others != Some(index) {
            let list = cx.listener(move |this, _: &ClickEvent, _, cx| {
                if let Some(open) = &mut this.open {
                    open.others = Some(index);
                }
                cx.notify();
            });
            return Some(inline_button("others", "Other ways to sign in", false, list, window, cx).aria_expanded(false).into_any_element());
        }
        let id = agent.id().to_string();
        let methods = others.into_iter().map(|method| {
            let id = id.clone();
            small(SharedString::from(format!("method-{}", method.id)), Variant::Secondary, method.name).disabled(off).on_click(cx.listener(move |this, _, window, cx| {
                if let Some(open) = &mut this.open {
                    open.others = None;
                }
                this.setup.update(cx, |setup, cx| setup.switch_method(&id, method.id.clone(), window, cx));
            }))
        });
        let methods: Vec<_> = methods.collect();
        let terminal = terminal.then(|| {
            let id = id.clone();
            let hand_over = cx.listener(move |this, _: &ClickEvent, window, cx| this.setup.update(cx, |setup, cx| setup.use_terminal(&id, window, cx)));
            small("use-terminal", Variant::Secondary, "Use a terminal").disabled(off).on_click(hand_over)
        });
        Some(div().w_full().flex().flex_wrap().items_center().gap(px(8.)).children(methods).children(terminal).into_any_element())
    }

    /// The open agent: which step it is at, and the numbered steps.
    fn open_row(&mut self, agent: &Agent, listed: bool, window: &mut Window, cx: &mut Cx) -> AnyElement {
        let flow = self.setup.read(cx).run(agent.id()).and_then(|run| run.flow.clone());
        let opened = |this: &Agents| {
            let marked = this.open.as_ref().is_some_and(|open| open.agent == agent.id() && open.flow.as_ref() == flow.as_ref().map(|flow| &flow.id) && open.opened);
            marked || matches!(flow.as_ref().and_then(|flow| flow.interaction.as_ref()), Some(AuthInteraction::Browser { opened: true, .. }))
        };
        let opened = opened(self);
        let (steps, current) = agent_steps(agent.step(), flow.as_ref(), opened, agent.signs_in_here());
        self.hold(agent, flow.as_ref(), steps.get(current), window, cx);

        let look = look(cx).tokens.clone();
        let bars = (0..steps.len()).map(|index| {
            let color = match index.cmp(&current) {
                std::cmp::Ordering::Less => look.success,
                std::cmp::Ordering::Equal => look.foreground,
                std::cmp::Ordering::Greater => look.border,
            };
            div().w(px(16.)).h(px(2.)).rounded_full().bg(color)
        });
        let at = div().flex().items_center().gap(px(8.)).child(format!("Step {} of {}", current.min(steps.len() - 1) + 1, steps.len())).child(div().flex().gap(px(2.)).children(bars));
        let id = agent.id().to_string();
        let cancel = cx.listener(move |this, _, window, cx| this.setup.update(cx, |setup, cx| setup.cancel(&id, window, cx)));
        let cancel = small("cancel", Variant::Secondary, "Cancel").name(format!("Cancel setup: {}", agent.entry.name)).on_click(cancel);
        let row = agent_row(agent, Some(at.into_any_element()), Some(cancel.into_any_element()), false, cx);

        let count = steps.len();
        let steps: Vec<_> = steps
            .into_iter()
            .enumerate()
            .map(|(index, step)| {
                let (done, now) = (index < current, index == current);
                let number = text(div(), if now { 500 } else { 400 }, 12., 16.).font_features(tabular()).flex().flex_none().items_center().justify_center().size(px(20.)).rounded_full();
                let number = match (done, now) {
                    (true, _) => number.text_color(look.success).child(icon("check", 14.)),
                    (_, true) => number.bg(look.foreground).text_color(look.background).child((index + 1).to_string()),
                    _ => number.border_1().border_color(look.border).text_color(look.text_secondary).child((index + 1).to_string()),
                };
                let body = self.step_body(index, &step, done, now, agent, flow.as_ref(), opened, listed, window, cx);
                sm().id(("step", index))
                    .role(Role::ListItem)
                    .aria_position_in_set(index + 1)
                    .aria_size_of_set(count)
                    .flex()
                    .gap(px(12.))
                    .when(!done && !now, |step| step.opacity(0.45))
                    .child(number)
                    .child(div().flex_1().min_w_0().children(body))
            })
            .collect();
        let list = div().id("steps").role(Role::List).aria_label(format!("Set up {}", agent.entry.name)).mb(px(12.)).ml(px(32.)).pt(px(4.)).flex().flex_col().gap(px(12.)).children(steps);
        div().child(row).child(list).into_any_element()
    }

    #[allow(clippy::too_many_arguments)]
    fn step_body(
        &self,
        index: usize,
        step: &AgentStep,
        done: bool,
        now: bool,
        agent: &Agent,
        flow: Option<&AuthFlow>,
        opened: bool,
        listed: bool,
        window: &mut Window,
        cx: &mut Cx,
    ) -> Vec<AnyElement> {
        let name = &agent.entry.name;
        let title = |line: String| text(div(), if done { 400 } else { 500 }, 14., 20.).child(line).into_any_element();
        if *step == AgentStep::Install {
            if done {
                let version = agent.status.as_ref().map(|status| status.version.as_str()).filter(|version| !version.is_empty());
                return vec![title(version.map_or("Installed".into(), |version| format!("Installed · {version}")))];
            }
            let mut body = vec![title(format!("Install {name}"))];
            if now {
                body.extend(self.install_body(agent, listed, window, cx));
            }
            return body;
        }
        let open = self.open.as_ref();
        let look = look(cx).tokens.clone();
        let said = |line: String| sm().mt(px(2.)).text_color(look.text_secondary).child(line).into_any_element();
        let actions = |children: Vec<AnyElement>| div().mt(px(8.)).flex().flex_wrap().items_center().gap_x(px(12.)).gap_y(px(8.)).children(children).into_any_element();
        let wrong = |line: String, small: bool, cx: &App| {
            let line = if small { xs().mt(px(4.)) } else { sm().mt(px(2.)) }.id("problem").role(Role::Alert).text_color(look.danger).child(words("problem-words", line, cx));
            line.into_any_element()
        };
        let sign_in_error = self.setup.read(cx).run(agent.id()).and_then(|run| run.sign_in_error.clone());
        let off = !listed || open.is_some_and(|open| open.pending);
        let error = open.and_then(|open| open.error.clone()).or_else(|| sign_in_error.clone());

        // A page whose link was copied is done, but only the user can open it.
        if let AgentStep::OpenPage { host } = step
            && done
        {
            let host = shown_host(host);
            if open.is_some_and(|open| open.unopened.is_some()) {
                let copy = self.copy_link(cx).map(IntoElement::into_any_element);
                return vec![title(format!("Sign in at {host}")), said(UNOPENED.into()), actions(copy.into_iter().collect())];
            }
            let again = self.open_again(window, cx);
            let line = sm().flex().flex_wrap().child(format!("{host} opened")).child(div().flex().gap(px(4.)).ml(px(4.)).text_color(look.text_secondary).child("·").child(again));
            return vec![line.into_any_element()];
        }
        let mut body = vec![title(match step {
            AgentStep::OpenPage { host } => format!("Sign in at {}", shown_host(host)),
            AgentStep::PasteCode { .. } => "Paste the code".into(),
            _ => format!("Sign in to {name}"),
        })];
        if !now {
            return body;
        }
        let ways = if *step == AgentStep::TerminalSignIn { None } else { self.other_ways(index, agent, flow, off, window, cx) };
        let id = agent.id().to_string();
        match step {
            AgentStep::Install => {}
            AgentStep::TerminalSignIn => {
                let terminal = cx.listener(move |this, _: &ClickEvent, window, cx| this.setup.update(cx, |setup, cx| setup.open_terminal(&id, window, cx)));
                body.push(said("Sign in from a terminal here. This page updates when you are done.".into()));
                body.push(actions(vec![small("open-terminal", Variant::Primary, "Open terminal").disabled(!agent.entry.can_login).on_click(terminal).into_any_element()]));
            }
            AgentStep::SignIn { status, message } => {
                let starting = self.setup.read(cx).run(agent.id()).is_some_and(|run| run.starting);
                let failed = sign_in_error.is_some() || *status == SignInStatus::Failed;
                body.push(match (failed, status) {
                    (true, _) => wrong(sign_in_error.or_else(|| message.clone()).unwrap_or_else(|| "Could not sign in.".into()), false, cx),
                    (_, SignInStatus::Verifying) => said("Checking your sign-in…".into()),
                    (_, SignInStatus::Stopped) if !starting => said("Sign-in stopped.".into()),
                    _ => said("Getting the sign-in page ready…".into()),
                });
                // An idle sign-in is about to start by itself; only a failed or stopped one needs a click.
                let again = (!starting && (failed || *status == SignInStatus::Stopped)).then(|| {
                    let again = cx.listener(move |this, _: &ClickEvent, window, cx| this.setup.update(cx, |setup, cx| setup.sign_in(&id, window, cx)));
                    small("start-again", Variant::Primary, "Start again").disabled(off).on_click(again).into_any_element()
                });
                body.push(actions(again.into_iter().chain(ways).collect()));
            }
            AgentStep::OpenPage { host } => {
                let host = shown_host(host);
                body.push(said(if opened {
                    format!("Finish signing in at {host}. This page updates when you are done.")
                } else {
                    format!("This opens {host} in your browser. Sign in with your account, then come back here.")
                }));
                let go = if opened {
                    self.open_again(window, cx).into_any_element()
                } else {
                    let go = cx.listener(|this, _: &ClickEvent, window, cx| this.open_page(window, cx));
                    small("open-page", Variant::Primary, format!("Open {host}")).disabled(off).on_click(go).into_any_element()
                };
                let copy = self.copy_link(cx).map(IntoElement::into_any_element);
                body.push(actions([go].into_iter().chain(copy).chain(ways).collect()));
                body.extend(error.map(|error| wrong(error, true, cx)));
            }
            AgentStep::PasteCode { host } => {
                body.push(said(format!("{} shows a code when you finish. Paste it here.", shown_host(host))));
                body.extend(self.code_form(host, off || flow.is_some_and(|flow| flow.phase == AuthPhase::Verifying), cx));
                body.push(actions(ways.into_iter().collect()));
                body.extend(error.map(|error| wrong(error, true, cx)));
            }
            AgentStep::Credentials { fields } => {
                body.push(self.credentials_form(fields, off || flow.is_some_and(|flow| flow.phase == AuthPhase::Verifying), cx));
                body.push(actions(ways.into_iter().collect()));
                body.extend(error.map(|error| wrong(error, true, cx)));
            }
        }
        body
    }

    fn finish_button(&self, off: bool, cx: &mut Cx) -> Button {
        small("finish", Variant::Primary, "Finish").disabled(off || !self.filled(cx)).on_click(cx.listener(|this, _, window, cx| this.submit(window, cx)))
    }

    fn code_form(&self, host: &str, off: bool, cx: &mut Cx) -> Option<AnyElement> {
        let (_, field) = self.open.as_ref()?.fields.first()?;
        let field = div().flex_1().min_w_0().child(Input::new(field, format!("Code from {}", shown_host(host))).content(InputContentType::Password).disabled(off));
        Some(div().mt(px(8.)).max_w(px(448.)).flex().items_end().gap(px(8.)).child(field).child(self.finish_button(off, cx)).into_any_element())
    }

    /// A key or other fields the CLI asks for. Secret fields stay masked; the values go to the CLI only.
    fn credentials_form(&self, fields: &[CredentialField], off: bool, cx: &mut Cx) -> AnyElement {
        let states = self.open.iter().flat_map(|open| &open.fields);
        let inputs: Vec<_> = fields
            .iter()
            .zip(states)
            .map(|(field, (_, state))| Input::new(state, field.label.clone()).labelled().disabled(off).when(field.secret, |input| input.content(InputContentType::Password)))
            .collect();
        let finish = div().flex().child(self.finish_button(off, cx));
        div().mt(px(8.)).max_w(px(448.)).flex().flex_col().gap(px(8.)).children(inputs).child(finish).into_any_element()
    }

    fn install_body(&self, agent: &Agent, listed: bool, window: &mut Window, cx: &mut Cx) -> Vec<AnyElement> {
        let look = look(cx).tokens.clone();
        let name = &agent.entry.name;
        let (install, start_error, preparing) = self.setup.read(cx).run(agent.id()).map_or((None, None, false), |run| (run.install.clone(), run.install_error.clone(), run.preparing));
        let running = installing(install.as_ref());
        let phase = install.as_ref().map(|install| install.phase);
        let failed = start_error.is_some() || phase == Some(InstallPhase::Failed);
        let command = install_command(agent).to_string();
        let output = install.map(|install| (install.message, install.output));
        let mut body = Vec::new();
        if failed {
            let message = output.as_ref().map(|(message, _)| message.clone()).filter(|message| !message.is_empty());
            let line = start_error.or(message).unwrap_or_else(|| "Could not install.".into());
            body.push(sm().mt(px(2.)).id("problem").role(Role::Alert).text_color(look.danger).child(words("problem-words", line, cx)).into_any_element());
        } else {
            let line = match phase {
                _ if running => "Installing…".into(),
                _ if preparing => "Starting the install…".into(),
                Some(InstallPhase::Cancelled) => "Install stopped.".into(),
                _ if command.is_empty() => format!("{DOWNLOADS}."),
                _ => "Installs with the official installer.".to_string(),
            };
            body.push(sm().mt(px(2.)).text_color(look.text_secondary).child(line).into_any_element());
        }
        let output = output.map(|(_, output)| output).unwrap_or_default();
        if let Some(last) = output.last().filter(|_| running) {
            let line = xs().mt(px(4.)).truncate().font_family(mono_family(cx)).text_color(look.text_secondary).child(last.clone());
            body.push(status("installer-line", line).into_any_element());
        }
        if failed && !output.is_empty() {
            let lines = output[output.len().saturating_sub(OUTPUT_LINES)..].join("\n");
            let lines = xs().font_family(mono_family(cx)).p(px(8.)).child(words("output-words", lines, cx));
            let area = ScrollArea::plain("installer-output", gpui_kit::component::scroll::ScrollbarAxis::Vertical).name(format!("{name} installer output")).max_h(px(160.));
            body.push(area.mt(px(8.)).rounded(radius::MD).bg(look.surface_muted).child(lines).into_any_element());
        }
        let id = agent.id().to_string();
        let retry = (!running && !preparing).then(|| {
            let retry = cx.listener(move |this, _: &ClickEvent, window, cx| this.setup.update(cx, |setup, cx| setup.prepare(&id, window, cx)));
            small("install", Variant::Primary, if failed { "Retry" } else { "Install" }).disabled(!listed || agent.entry.install.trim().is_empty()).on_click(retry)
        });
        let shown = self.open.as_ref().is_some_and(|open| open.show_command) && !command.is_empty();
        let show = (!command.is_empty()).then(|| {
            let toggle = cx.listener(|this, _: &ClickEvent, _, cx| {
                if let Some(open) = &mut this.open {
                    open.show_command = !open.show_command;
                }
                cx.notify();
            });
            inline_button("show-command", if shown { "Hide command" } else { "Show command" }, false, toggle, window, cx).aria_expanded(shown)
        });
        body.push(div().mt(px(8.)).flex().flex_wrap().items_center().gap_x(px(12.)).gap_y(px(8.)).children(retry).children(show).into_any_element());
        if shown {
            let line =
                code("install-command", command, cx).id("command").role(Role::Code).aria_label(format!("{name} install command")).mt(px(8.)).rounded(radius::MD).bg(look.surface_muted).p(px(8.));
            body.push(line.into_any_element());
        }
        body
    }

    /// Add more agents: the fold, and the grid of the agents to add when it is open.
    fn more_agents(&self, groups: &Groups, listed: bool, window: &mut Window, cx: &mut Cx) -> Vec<AnyElement> {
        let shown = self.more.unwrap_or(false);
        // With rows above it, the fold only adds agents; alone, it is where setup starts.
        let lists = !groups.first_class.is_empty() || !groups.found.is_empty();
        let look = look(cx).tokens.clone();
        let focus = kept_focus("more", window, cx);
        let ring = focus_visible(&focus, window).then(|| focus_ring(radius::MD, 0., 1., cx));
        let label = if lists { "Add more agents" } else { "Set up an agent" };
        // A quiet preview of what the fold holds; the names are inside it.
        let marks = div().flex().items_center().gap(px(8.)).opacity(0.6).children(groups.available.iter().take(6).map(|agent| mark(&agent.entry, 14., cx)));
        let chevron = icon("chevron-down", 16.).text_color(look.text_secondary).when(shown, |icon| icon.transform(Transformation::rotate(percentage(0.5))));
        let foreground = look.foreground;
        let fold = div()
            .id("more")
            .role(Role::Button)
            .aria_label(label)
            .aria_expanded(shown)
            .group("more")
            .track_focus(&focus)
            .tab_index(0)
            .relative()
            .flex()
            .w_full()
            .min_h(px(40.))
            .items_center()
            .gap(px(12.))
            .rounded(radius::MD)
            .cursor_pointer()
            .children(ring)
            .child(row_icon(cx).child(icon("plus", 16.)))
            .child(sm().text_color(if lists { look.text_secondary } else { look.foreground }).group_hover("more", move |style| style.text_color(foreground)).child(label))
            .when(!shown && !groups.available.is_empty(), |fold| fold.child(marks))
            .child(div().ml_auto().child(chevron))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.more = Some(!shown);
                cx.notify();
            }));
        let mut rows = vec![fold.into_any_element()];
        if shown {
            let columns = if f32::from(window.viewport_size().width) >= 640. { 2 } else { 1 };
            let available: Vec<_> = groups.available.iter().map(|agent| self.other_row(agent, true, listed, cx).min_w_0()).collect();
            rows.push(div().grid().grid_cols(columns).gap_x(px(32.)).children(available).into_any_element());
            let add = small("add", Variant::Secondary, "Add").disabled(!listed).on_click(|_, window, cx| provider_views::add_custom(window, cx));
            let own = sm().flex_1().min_w_0().text_color(look.text_secondary).child("Any agent that speaks the Agent Client Protocol");
            rows.push(div().flex().min_h(px(36.)).items_center().gap(px(12.)).child(row_icon(cx).child(icon("plus", 16.))).child(own).child(add).into_any_element());
        }
        rows
    }
}

fn shown_host(host: &str) -> &str {
    if host.is_empty() { THE_PAGE } else { host }
}

impl Render for Agents {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Agents>) -> impl IntoElement {
        let setup = self.setup.read(cx);
        let (groups, listed, all) = (setup.groups(cx), setup.listed(cx), setup.offers_all(cx));
        let (open, queue) = (setup.open(&groups), setup.queue.clone());
        // Opened once the finished checks find nothing, since adding an agent is then the task.
        if self.more.is_none() && !groups.checking && groups.found.is_empty() && groups.first_class.is_empty() {
            self.more = Some(true);
        }
        let look = look(cx).tokens.clone();
        let left = to_set_up(&groups);
        let (bright, muted) = headline(groups.ready);
        let words = text(div(), 400, 24., 32.)
            .id("headline")
            .role(Role::Heading)
            .aria_level(1)
            .aria_label(format!("{bright} {muted}"))
            .min_w_0()
            .child(Label::new(bright).then(&format!(" {muted}"), look.text_secondary).tracking(-0.025).balance());
        let set_up_all = (left.len() > 1).then(|| {
            let off = !listed || all_queued(&self.setup, &left, cx);
            let left = left.clone();
            small("set-up-all", Variant::Secondary, "Set up all").disabled(off).on_click(cx.listener(move |this, _, window, cx| this.start(left.clone(), window, cx)))
        });

        let mut rows = Vec::new();
        for agent in &groups.first_class {
            let id = agent.id();
            let needs_work = left.iter().any(|left| left == id);
            rows.push(if open.as_deref() == Some(id) {
                self.open_row(agent, listed, window, cx)
            } else {
                let waiting = needs_work && queue.iter().any(|queued| queued == id);
                let primary = open.is_none() && left.first().is_some_and(|first| first == id);
                self.closed_row(agent, waiting, primary, listed, cx).into_any_element()
            });
        }
        rows.extend(groups.found.iter().map(|agent| self.other_row(agent, false, listed, cx).into_any_element()));
        if groups.checking && rows.is_empty() {
            rows.push(status("checking", text(div(), 400, 14., 40.).text_color(look.text_secondary).child("Checking this computer…")).into_any_element());
        }
        if all {
            rows.extend(self.more_agents(&groups, listed, window, cx));
        }
        div()
            .child(div().flex().flex_wrap().items_center().justify_between().gap(px(12.)).child(words).children(set_up_all))
            .child(div().mt(px(40.)).border_t_1().border_color(fade(look.border, 0.6)).child(section("Agents", window, cx).children(rows)))
    }
}
