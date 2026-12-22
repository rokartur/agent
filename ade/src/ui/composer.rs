//! The composer: the banner stack, the prompt with `@` file and model chips, `/` commands and `$` skills, attachments,
//! the pickers and the context meter.

use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::rc::Rc;

use gpui_kit::base::TestSupportExt as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Enter, Escape, InlineToken, InlineTokenSpan, InputEvent, MoveDown, MoveUp, Paste, Textarea, TextareaState};
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenuItem};
use gpui_kit::component::message_scroller::MessageScrollerState;
use gpui_kit::component::notification::Notification;
use gpui_kit::component::popover::Popover;
use gpui_kit::component::progress::ProgressCircle;
use gpui_kit::component::questionnaire::{
    Questionnaire, QuestionnaireActions, QuestionnaireChoice, QuestionnaireChoiceDefinition, QuestionnaireChoices, QuestionnaireDescription, QuestionnaireEvent, QuestionnaireInput,
    QuestionnaireInputDefinition, QuestionnaireItem, QuestionnaireItemDefinition, QuestionnaireNext, QuestionnairePrevious, QuestionnaireState, QuestionnaireSubmission, QuestionnaireSubmit,
    QuestionnaireTitle,
};
use gpui_kit::component::searchable_list::{SearchableListItem, SearchableVec};
use gpui_kit::component::select::{Select, SelectEvent, SelectState};
use gpui_kit::component::speech::{SpeechButton, SpeechEvent, SpeechState, SpeechWaveform};
use gpui_kit::component::spinner::Spinner;
use gpui_kit::component::{ActiveTheme as _, Icon, IconName, IndexPath, Sizable as _, StyledExt as _, WindowExt as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use rust_i18n::t;
use serde_json::{Map, Value, json};

use crate::event::{Choice, ConfigOption, Event, Limits, Tokens};
use crate::session::{Queued, Session, default_command, image_mime};
use crate::store::SessionMeta;
use crate::ui::icons::AppIcon;
use crate::ui::model_picker::{self, Harness, ModelPicker, Picked, SwitchAgent};
use crate::ui::{self, CONTROL, CONTROL_SMALL, MENU_ROW, TEXT, Tone, Variant};

/// How many matches the `@` and `/` menu shows.
const MENU_ROWS: usize = 8;
/// How many of those rows threads may take, above the files.
const THREAD_ROWS: usize = 3;
/// Below this width the pickers fold into one menu.
const NARROW: f32 = 560.;
/// The composer's widest; the workspace pickers above it take the same width.
pub const WIDTH: f32 = 760.;
/// What one attached image costs in context, roughly: the usual size of an image block in tokens.
const IMAGE_TOKENS: u64 = 1600;

/// The mark of each agent in `agents::KNOWN`, by name; an agent without one gets ADE's.
const AGENT_MARKS: [(&str, &str); 9] = [
    ("agent", "brands/agent.svg"),
    ("agent serve", "brands/agent.svg"),
    ("Codex", "brands/openai.svg"),
    ("Gemini CLI", "brands/geminicli.svg"),
    ("OpenCode", "brands/opencode.svg"),
    ("Claude Code", "brands/claude.svg"),
    ("Claude Code in a terminal", "brands/claude.svg"),
    ("Codex in a terminal", "brands/openai.svg"),
    ("Cursor", "brands/cursor.svg"),
];

/// When a limit resets, in local time: the time of day within a day, else the month and day.
fn resets(at: u64) -> String {
    if at.saturating_sub(crate::store::now_ms() / 1000) < 86_400 {
        let local = crate::wake::local(at);
        return format!("at {:02}:{:02}", local.hour, local.minute);
    }
    format!("on {}", crate::wake::date(at))
}

/// Provider marks for model names: the first word found in a model's name or id picks its mark.
const MODEL_MARKS: [(&[&str], &str); 8] = [
    (&["claude", "opus", "sonnet", "haiku", "anthropic"], "brands/claude.svg"),
    (&["gpt", "codex", "openai", "o1", "o3", "o4"], "brands/openai.svg"),
    (&["gemini", "gemma"], "brands/gemini.svg"),
    (&["grok", "xai"], "brands/grok.svg"),
    (&["deepseek"], "brands/deepseek.svg"),
    (&["mistral", "codestral", "devstral", "magistral"], "brands/mistral.svg"),
    (&["qwen"], "brands/qwen.svg"),
    (&["kimi", "moonshot"], "brands/kimi.svg"),
];

pub struct Composer {
    session: Entity<Session>,
    pub input: Entity<TextareaState>,
    attachments: Vec<String>,
    /// Pickers for the options but the model and the effort, which the model menu sets.
    pickers: Vec<(ConfigOption, Entity<SelectState<SearchableVec<Pick>>>)>,
    pub(crate) models: Entity<ModelPicker>,
    files: Option<Vec<String>>,
    loading_files: bool,
    /// The open pull requests of the session's repository, number and title.
    pulls: Option<Vec<(u64, String)>>,
    loading_pulls: bool,
    /// The `gh` program; tests point it at a fake one.
    gh: String,
    menu: Option<Menu>,
    question: Option<(Value, Entity<QuestionnaireState>, Vec<Asked>)>,
    /// The running agent's version and, once `--version` answered, the one installed on `PATH`.
    versions: Option<(String, Option<String>)>,
    /// The composer's width at the last paint, which decides whether the pickers fold.
    width: Rc<Cell<Pixels>>,
    /// Enter sends, else `mod+enter` does; read from the settings when the composer opens.
    enter_sends: bool,
    /// The thread is scrolled far up and the editor is not focused: the composer is one line.
    collapsed: bool,
    /// Dictation into the editor through the system recognizer, and why the last session failed.
    speech: Entity<SpeechState>,
    speech_error: Option<String>,
    /// What render shows of the session, copied when it notifies: render reads no session, since a view that reads an
    /// entity is drawn again whenever it changes, and a streaming session changes every frame.
    drawn: Drawn,
    _subscriptions: Vec<Subscription>,
}

/// What the composer draws from its session.
#[derive(PartialEq)]
struct Drawn {
    working: bool,
    starting: bool,
    tui_exited: bool,
    usage: Option<(u64, u64)>,
    cost: Option<f64>,
    last_tokens: Option<Tokens>,
    queued: Vec<Queued>,
    needs_you: Option<Event>,
    archived: bool,
    unreachable: Option<String>,
    stash: Vec<String>,
    limits: Option<Limits>,
    account: String,
}

impl Drawn {
    fn of(session: &Session, needs_you: Option<Event>) -> Drawn {
        Drawn {
            working: session.working(),
            starting: session.starting_slowly(),
            tui_exited: session.tui_exited(),
            usage: session.usage,
            cost: session.cost,
            last_tokens: session.turn.tokens,
            queued: session.turn.queued.clone(),
            needs_you,
            archived: session.meta.archived,
            unreachable: session.unreachable_host().map(String::from),
            stash: session.meta.stash.clone(),
            limits: session.limits.clone(),
            account: session.meta.account.clone(),
        }
    }
}

/// The `@`, `/` or `$` menu over the token that ends at the cursor.
struct Menu {
    /// The token's byte range in the prompt.
    range: std::ops::Range<usize>,
    items: Vec<MenuItem>,
    selected: usize,
}

struct MenuItem {
    label: String,
    /// The chip's text in the prompt, the label it shows, and the id it carries: a path, a command or `model:<value>`.
    text: String,
    chip: String,
    id: String,
    /// A model mention sets this picker to this value.
    model: Option<(String, String)>,
}

/// One question as the card lays it out: its name, its choice values, and whether it takes typed text.
type Asked = (SharedString, Vec<SharedString>, bool);

type PickerState = Entity<SelectState<SearchableVec<Pick>>>;

pub enum ComposerEvent {
    /// A prompt went with `mod+enter`: show the next session.
    SentNext,
    /// A prompt went with `mod+alt+enter`: it runs in the background and a new draft opens.
    SentNew,
    /// Shift-click on a model: the draft also goes to a new session with `option` set to `value`; it stays here.
    SendToModel { option: ConfigOption, value: String, prompt: Queued },
    /// A prompt that starts with `/btw` or `/side`: its question goes to a side chat and the thread keeps working.
    SideChat { prompt: Queued },
}

impl EventEmitter<ComposerEvent> for Composer {}

actions!(composer, [SendInBackground]);

#[derive(Clone)]
struct Pick {
    value: String,
    name: SharedString,
    icon: Option<&'static str>,
    /// A line under the name in the menu, for the modes.
    description: Option<SharedString>,
}

impl Pick {
    fn label(&self) -> AnyElement {
        let Some(icon) = self.icon else { return self.name.clone().into_any_element() };
        h_flex().gap_1p5().child(Icon::empty().path(icon).size_4()).child(self.name.clone()).into_any_element()
    }

    fn menu_row(&self, cx: &App) -> AnyElement {
        let Some(description) = self.description.clone() else { return self.label() };
        let text = v_flex().gap_0p5().child(div().font_medium().child(self.name.clone())).child(div().text_xs().text_color(cx.theme().muted_foreground).child(description));
        h_flex().py_1().gap_2p5().items_start().children(self.icon.map(|icon| div().pt_0p5().child(Icon::empty().path(icon).size_4()))).child(text).into_any_element()
    }

    fn mode(choice: &Choice) -> Pick {
        let (name, description, icon) = mode_text(choice);
        Pick { value: choice.value.clone(), name, icon, description }
    }
}

/// A mode's name, line under it and icon: ADE's own for the modes it knows, the agent's for the rest.
pub(crate) fn mode_text(choice: &Choice) -> (SharedString, Option<SharedString>, Option<&'static str>) {
    let known = match choice.value.as_str() {
        "ask" | "default" => Some((t!("mode.supervised"), t!("mode.supervised_line"), "icons/mode-supervised.svg")),
        "acceptEdits" | "accept-edits" => Some((t!("mode.accept_edits"), t!("mode.accept_edits_line"), "icons/mode-accept-edits.svg")),
        "auto" => Some((t!("mode.auto"), t!("mode.auto_line"), "icons/mode-auto.svg")),
        "full-access" | "bypassPermissions" => Some((t!("mode.full_access"), t!("mode.full_access_line"), "icons/mode-full-access.svg")),
        "plan" => Some((t!("mode.plan"), t!("mode.plan_line"), "icons/mode-plan.svg")),
        _ => None,
    };
    match known {
        Some((name, description, icon)) => (name.to_string().into(), Some(description.to_string().into()), Some(icon)),
        None => (choice.name.clone().into(), Some(choice.description.clone().into()).filter(|line: &SharedString| !line.is_empty()), None),
    }
}

impl SearchableListItem for Pick {
    type Value = String;

    fn title(&self) -> SharedString {
        self.name.clone()
    }

    fn display_title(&self) -> Option<AnyElement> {
        self.icon.map(|_| self.label())
    }

    fn render(&self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        self.menu_row(cx)
    }

    fn value(&self) -> &String {
        &self.value
    }
}

impl Composer {
    pub fn new(session: Entity<Session>, window: &mut Window, cx: &mut Context<Composer>) -> Composer {
        let draft = session.read(cx).meta.draft.clone();
        let enter_sends = session.read(cx).enter_sends();
        let input = cx.new(|cx| TextareaState::new(window, cx).auto_grow(2, 12).submit_on_enter(enter_sends).placeholder(t!("composer.placeholder").to_string()).default_value(draft));
        let harnesses = crate::agents::on_path().into_iter().map(|known| Harness { name: known.name, mark: agent_mark(known.name), command: known.command_line() }).collect();
        let speech = cx.new(SpeechState::new);
        let store = session.read(cx).store();
        let models = cx.new(|cx| ModelPicker::new(harnesses, store, window, cx));
        let subscriptions = vec![
            cx.subscribe_in(&models, window, Composer::on_pick),
            cx.subscribe_in(&input, window, Composer::on_input),
            cx.subscribe(&models, |this, _, SwitchAgent { command, model }, cx| {
                this.session.update(cx, |session, cx| session.switch_agent(command.clone(), model.clone(), cx));
            }),
            cx.observe_in(&session, window, |this, _, window, cx| this.sync(window, cx)),
            cx.subscribe_in(&speech, window, Composer::on_speech),
        ];
        let drawn = Drawn::of(session.read(cx), session.read(cx).needs_you().cloned());
        let mut composer = Composer {
            session,
            input,
            attachments: Vec::new(),
            pickers: Vec::new(),
            models,
            files: None,
            loading_files: false,
            pulls: None,
            loading_pulls: false,
            gh: "gh".into(),
            menu: None,
            question: None,
            versions: None,
            width: Rc::new(Cell::new(px(f32::MAX))),
            enter_sends,
            collapsed: false,
            speech,
            speech_error: None,
            drawn,
            _subscriptions: subscriptions,
        };
        composer.sync(window, cx);
        composer
    }

    /// Rebuilds the pickers when the agent's options change and the question card when a new question comes, and checks
    /// the installed agent's version against the running one.
    fn sync(&mut self, window: &mut Window, cx: &mut Context<Composer>) {
        let session = self.session.read(cx);
        let config = session.offered();
        let (command, cwd, prompted) = (crate::session::command_of(&session.meta), session.meta.cwd.clone(), session.prompted());
        let open = session.needs_you().cloned();
        let running = session.agent_version.clone();
        if !running.is_empty() && self.versions.as_ref().is_none_or(|(checked, _)| *checked != running) {
            self.check_version(running, cx);
        }
        let in_menu = config.iter().filter(|option| model_picker::holds(option)).cloned().collect();
        self.models.update(cx, |models, cx| {
            models.set_options(in_menu, cx);
            models.set_session(command, cwd, prompted, cx);
        });
        let own: Vec<ConfigOption> = config.into_iter().filter(|option| !model_picker::holds(option)).collect();
        let shown: Vec<&ConfigOption> = self.pickers.iter().map(|(option, _)| option).collect();
        let rebuilt = shown != own.iter().collect::<Vec<_>>();
        if rebuilt {
            self.pickers = own.into_iter().map(|option| self.picker(option, window, cx)).collect();
        }
        let drawn = Drawn::of(self.session.read(cx), open.clone());
        match open {
            Some(Event::Question { request, schema, .. }) if self.question.as_ref().is_none_or(|(asked, ..)| *asked != request) => {
                let (state, layout) = self.questionnaire(request.clone(), &schema, window, cx);
                self.question = Some((request, state, layout));
            }
            Some(Event::Question { .. }) => {}
            _ => self.question = None,
        }
        // A streamed chunk notifies the session every frame; the composer repaints only when what it draws changed.
        if rebuilt || self.drawn != drawn {
            self.drawn = drawn;
            cx.notify();
        }
    }

    fn picker(&self, option: ConfigOption, window: &mut Window, cx: &mut Context<Composer>) -> (ConfigOption, Entity<SelectState<SearchableVec<Pick>>>) {
        let picks: Vec<Pick> = option
            .choices
            .iter()
            .map(|choice| match option.category.as_str() {
                "mode" => Pick::mode(choice),
                _ => Pick { value: choice.value.clone(), name: choice.name.clone().into(), icon: None, description: None },
            })
            .collect();
        let selected = picks.iter().position(|pick| pick.value == option.current).map(|row| IndexPath::default().row(row));
        let state = cx.new(|cx| SelectState::new(SearchableVec::new(picks), selected, window, cx).searchable(option.choices.len() > 8));
        let picked = option.clone();
        cx.subscribe(&state, move |this, _, event: &SelectEvent<SearchableVec<Pick>>, cx| {
            if let SelectEvent::Confirm(Some(value)) = event {
                this.session.update(cx, |session, cx| session.set_option(&picked.id, value.clone(), cx));
            }
        })
        .detach();
        (option, state)
    }

    /// Sets the option picked in the model menu; a shift-click on a model sends the draft to a new session on it instead.
    fn on_pick(&mut self, _: &Entity<ModelPicker>, picked: &Picked, window: &mut Window, cx: &mut Context<Composer>) {
        let Picked { option, value } = picked;
        if !(window.modifiers().shift && option.category == "model") {
            return self.session.update(cx, |session, cx| session.set_option(&option.id, value.clone(), cx));
        }
        let input = self.input.read(cx);
        let text = without_model_chips(&input.value(), input.tokens()).trim().to_string();
        if !text.is_empty() {
            let prompt = Queued { text, attachments: self.attachments.clone() };
            cx.emit(ComposerEvent::SendToModel { option: option.clone(), value: value.clone(), prompt });
        }
    }

    /// Focuses the picker of the ACP category `category`; the agent, the model, the effort and the mode open the model
    /// menu.
    pub fn focus_picker(&self, category: &str, window: &mut Window, cx: &mut Context<Composer>) {
        if category == "agent" || model_picker::CATEGORIES.contains(&category) {
            return self.models.update(cx, |models, cx| models.show(window, cx));
        }
        if let Some((_, picker)) = self.pickers.iter().find(|(option, _)| option.category == category) {
            picker.update(cx, |picker, cx| picker.focus(window, cx));
        }
    }

    fn on_input(&mut self, _: &Entity<TextareaState>, event: &InputEvent, window: &mut Window, cx: &mut Context<Composer>) {
        match event {
            InputEvent::Change => self.update_menu(cx),
            InputEvent::PressEnter { shift: false, secondary: false } if self.menu.is_none() && self.enter_sends => {
                self.send(window, cx);
            }
            // With Enter for new lines, `mod+enter` is the plain send; interrupt and next are in the send menu.
            InputEvent::PressEnter { secondary: true, .. } if !self.enter_sends => {
                self.send(window, cx);
            }
            // While a turn runs it interrupts; otherwise it sends and moves on to the next session.
            InputEvent::PressEnter { secondary: true, .. } => self.interrupt(window, cx),
            _ => {}
        }
    }

    #[cfg(test)]
    fn use_speech(&mut self, speech: Entity<SpeechState>, window: &mut Window, cx: &mut Context<Composer>) {
        self._subscriptions.push(cx.subscribe_in(&speech, window, Composer::on_speech));
        self.speech = speech;
    }

    /// The pill beside the mic while dictating: the level meter and the words heard so far. Absent otherwise, so the
    /// meter draws no frames.
    fn render_dictation(&self, cx: &mut Context<Composer>) -> Option<impl IntoElement + use<>> {
        let speech = self.speech.read(cx);
        if !speech.status().is_active() {
            return None;
        }
        let theme = cx.theme();
        Some(
            h_flex()
                .id("dictation")
                .test_support()
                .h(CONTROL_SMALL)
                .max_w(px(320.))
                .gap_2()
                .px_3()
                .rounded_full()
                .border_1()
                .border_color(theme.border)
                .text_xs()
                .text_color(theme.muted_foreground)
                .child(SpeechWaveform::new(&self.speech).w(px(48.)).small())
                .child(div().min_w_0().truncate().child(speech.transcript())),
        )
    }

    fn on_speech(&mut self, _: &Entity<SpeechState>, event: &SpeechEvent, window: &mut Window, cx: &mut Context<Composer>) {
        match event {
            SpeechEvent::Started => self.speech_error = None,
            SpeechEvent::Final(text) if !text.is_empty() => self.input.update(cx, |input, cx| {
                input.replace(format!("{text} "), window, cx);
                input.focus(window, cx);
            }),
            SpeechEvent::Error(error) => self.speech_error = Some(error.to_string()),
            _ => return,
        }
        cx.notify();
    }

    /// While a turn runs it ends the turn and sends the prompt; otherwise it sends and moves on to the next session.
    fn interrupt(&mut self, window: &mut Window, cx: &mut Context<Composer>) {
        let working = self.session.read(cx).working();
        let Some(prompt) = self.take_prompt(window, cx) else { return };
        self.session.update(cx, |session, cx| session.interrupt(prompt, cx));
        if !working {
            cx.emit(ComposerEvent::SentNext);
        }
    }

    #[cfg(test)]
    pub fn enter_sends(&self) -> bool {
        self.enter_sends
    }

    pub fn set_enter_sends(&mut self, enter_sends: bool, cx: &mut Context<Composer>) {
        self.enter_sends = enter_sends;
        self.input.update(cx, |input, cx| input.set_submit_on_enter(enter_sends, cx));
    }

    /// Puts the draft aside, newest last.
    fn stash(&mut self, window: &mut Window, cx: &mut Context<Composer>) {
        let draft = self.input.read(cx).value().trim().to_string();
        if draft.is_empty() {
            return;
        }
        self.session.update(cx, |session, cx| session.update_meta(|meta| meta.stash.push(draft), cx));
        self.input.update(cx, |input, cx| input.set_value("", window, cx));
    }

    /// Brings stashed draft `ix` back into the editor; the draft there takes its place in the stash.
    fn restore(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Composer>) {
        let current = self.input.read(cx).value().trim().to_string();
        let restored = self.session.update(cx, |session, cx| {
            let mut restored = String::new();
            session.update_meta(
                |meta| {
                    restored = meta.stash.remove(ix);
                    if !current.is_empty() {
                        meta.stash.push(current);
                    }
                },
                cx,
            );
            restored
        });
        self.input.update(cx, |input, cx| {
            input.set_value(restored, window, cx);
            input.focus(window, cx);
        });
    }

    /// Collapses to one line while the thread is read far from its end; 12 rows is about two screens of a thread.
    pub fn follow(&mut self, scroller: &Entity<MessageScrollerState>, cx: &mut Context<Composer>) {
        let observation = cx.observe(scroller, |this, scroller, cx| {
            let scroller = scroller.read(cx);
            let far = scroller.is_scrolled_up() && scroller.item_count().saturating_sub(scroller.logical_scroll_top().item_ix) > 12;
            if far != this.collapsed {
                this.collapsed = far;
                cx.notify();
            }
        });
        self._subscriptions.push(observation);
    }

    /// Sends the prompt, or queues it while a turn runs; true when there was one.
    pub fn send(&mut self, window: &mut Window, cx: &mut Context<Composer>) -> bool {
        let Some(prompt) = self.take_prompt(window, cx) else { return false };
        self.session.update(cx, |session, cx| {
            if session.gate().is_some() {
                session.push(vec![Event::Decided], cx);
            }
            session.send(prompt.text, prompt.attachments, cx);
        });
        true
    }

    /// The prompt in the editor with its attachments, which leave the editor empty. A `/btw` prompt leaves for a side
    /// chat, so there is none for this session.
    fn take_prompt(&mut self, window: &mut Window, cx: &mut Context<Composer>) -> Option<Queued> {
        let input = self.input.read(cx);
        let text = without_model_chips(&input.value(), input.tokens()).trim().to_string();
        if text.is_empty() && self.attachments.is_empty() {
            return None;
        }
        let attachments = std::mem::take(&mut self.attachments);
        self.input.update(cx, |input, cx| input.set_value("", window, cx));
        self.menu = None;
        cx.notify();
        if let Some(question) = side_question(&text) {
            cx.emit(ComposerEvent::SideChat { prompt: Queued { text: question.to_string(), attachments } });
            return None;
        }
        Some(Queued { text, attachments })
    }

    /// Puts a queued prompt back in the editor to change it.
    fn edit_queued(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Composer>) {
        let prompt = self.session.update(cx, |session, cx| {
            cx.notify();
            session.turn.queued.remove(ix)
        });
        self.attachments.extend(prompt.attachments);
        self.input.update(cx, |input, cx| {
            input.set_value(prompt.text, window, cx);
            input.focus(window, cx);
        });
    }

    fn update_menu(&mut self, cx: &mut Context<Composer>) {
        let input = self.input.read(cx);
        let text = input.value().to_string();
        let cursor = input.cursor().min(text.len());
        let start = text[..cursor].rfind(char::is_whitespace).map_or(0, |at| at + 1);
        let token = &text[start..cursor];
        if token.starts_with('@') && self.pulls.is_none() {
            self.load_pulls(cx);
        }
        let session = self.session.read(cx);
        let items: Vec<MenuItem> = if let Some(query) = token.strip_prefix('@') {
            let Some(files) = &self.files else {
                self.load_files(cx);
                return;
            };
            let mut items = model_mentions(&session.config, query);
            items.extend(thread_mentions(&session.store().borrow().sessions(), &session.meta.id, query));
            items.extend(pull_mentions(self.pulls.as_deref().unwrap_or_default(), query));
            for path in ranked(files.iter().map(String::as_str), query) {
                let name = path.rsplit('/').next().unwrap_or(path).to_string();
                items.push(MenuItem { label: path.to_string(), text: format!("@{path}"), chip: name, id: path.to_string(), model: None });
            }
            items.truncate(MENU_ROWS);
            items
        } else if let Some(query) = token.strip_prefix('/').filter(|_| start == 0) {
            let query = query.to_lowercase();
            let hidden = session.settings().hidden_skills;
            let commands = session
                .commands
                .iter()
                .filter(|command| command.name.to_lowercase().contains(&query) && !hidden.iter().any(|skill| command.name.strip_prefix("skill:") == Some(skill.as_str())))
                .take(MENU_ROWS);
            commands
                .map(|command| {
                    let text = format!("/{}", command.name);
                    MenuItem { label: menu_label(&text, command), chip: text.clone(), id: text.clone(), text, model: None }
                })
                .collect()
        } else if let Some(query) = token.strip_prefix('$').filter(|_| start == 0) {
            let query = query.to_lowercase();
            let hidden = session.settings().hidden_skills;
            let skills = session
                .commands
                .iter()
                .filter_map(|command| Some((command.name.strip_prefix("skill:")?, command)))
                .filter(|(skill, _)| skill.to_lowercase().contains(&query) && !hidden.iter().any(|hidden| hidden == skill));
            skills
                .take(MENU_ROWS)
                .map(|(skill, command)| {
                    let text = format!("/{}", command.name);
                    MenuItem { label: menu_label(&format!("${skill}"), command), chip: format!("${skill}"), id: text.clone(), text, model: None }
                })
                .collect()
        } else {
            Vec::new()
        };
        self.menu = (!items.is_empty()).then_some(Menu { range: start..cursor, items, selected: 0 });
        cx.notify();
    }

    /// The files of the session's directory, once, off the UI thread.
    fn load_files(&mut self, cx: &mut Context<Composer>) {
        if self.loading_files {
            return;
        }
        self.loading_files = true;
        let cwd = self.session.read(cx).meta.cwd.clone();
        let listing = cx.background_spawn(async move { crate::ui::files::list(&PathBuf::from(cwd)) });
        cx.spawn(async move |this, cx| {
            let files = listing.await.unwrap_or_default();
            let _ = this.update(cx, |this, cx| {
                this.files = Some(files);
                this.update_menu(cx);
            });
        })
        .detach();
    }

    /// The open pull requests of the session's repository, once, off the UI thread.
    fn load_pulls(&mut self, cx: &mut Context<Composer>) {
        if self.loading_pulls {
            return;
        }
        self.loading_pulls = true;
        let (cwd, gh) = (PathBuf::from(&self.session.read(cx).meta.cwd), self.gh.clone());
        let listing = cx.background_spawn(async move { crate::workspace::open_pull_requests(&cwd, &gh) });
        cx.spawn(async move |this, cx| {
            let pulls = listing.await;
            let _ = this.update(cx, |this, cx| {
                this.pulls = Some(pulls);
                this.update_menu(cx);
            });
        })
        .detach();
    }

    /// Fetches pull request `number` off the UI thread and attaches its title, body and diff.
    fn attach_pull(&mut self, number: u64, window: &mut Window, cx: &mut Context<Composer>) {
        let session = self.session.read(cx);
        let (cwd, gh) = (PathBuf::from(&session.meta.cwd), self.gh.clone());
        let path = session.store().borrow().root.join("pulls").join(format!("{}-{number}.md", session.meta.id));
        let fetched = cx.background_spawn(async move { crate::workspace::write_pull_request(&cwd, &gh, number, &path).map(|()| path) });
        cx.spawn_in(window, async move |this, cx| {
            let fetched = fetched.await;
            let _ = this.update_in(cx, |this, window, cx| match fetched {
                Ok(path) => this.attach(&[path], cx),
                Err(error) => window.push_notification(Notification::error(error), cx),
            });
        })
        .detach();
    }

    /// Replaces the token at the cursor with the picked item's chip and a space; a model mention also sets the model.
    fn accept(&mut self, window: &mut Window, cx: &mut Context<Composer>) {
        let Some(mut menu) = self.menu.take() else { return };
        let item = menu.items.swap_remove(menu.selected);
        let pull = item.id.strip_prefix("pr:").and_then(|number| number.parse().ok());
        let chip = InlineToken::new(item.id, item.text).with_label(item.chip);
        self.input.update(cx, |input, cx| {
            if input.replace_range_with_token(menu.range, chip, window, cx).is_ok() {
                input.replace(" ", window, cx);
            }
        });
        if let Some((option, value)) = item.model {
            self.session.update(cx, |session, cx| session.set_option(&option, value, cx));
        }
        if let Some(number) = pull {
            self.attach_pull(number, window, cx);
        }
        cx.notify();
    }

    /// Asks the agent command on `PATH` for its version, to offer a restart when it differs from the running one.
    fn check_version(&mut self, running: String, cx: &mut Context<Composer>) {
        self.versions = Some((running, None));
        let command = self.session.read(cx).meta.command.clone();
        let program = command.first().cloned().unwrap_or_else(|| default_command()[0].clone());
        let asked = cx.background_spawn(async move { Command::new(program).arg("--version").output() });
        cx.spawn(async move |this, cx| {
            let Ok(output) = asked.await else { return };
            let installed = installed_version(&String::from_utf8_lossy(&output.stdout));
            let _ = this.update(cx, |this, cx| {
                if let Some((_, known)) = &mut this.versions {
                    *known = installed;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    #[cfg(test)]
    pub fn attachments(&self) -> &[String] {
        &self.attachments
    }

    pub fn attach(&mut self, paths: &[PathBuf], cx: &mut Context<Composer>) {
        self.attachments.extend(paths.iter().map(|path| path.to_string_lossy().into_owned()));
        cx.notify();
    }

    /// Puts `text` in the editor and focuses it, for the thread's "Edit" on a plan.
    pub fn set_draft(&mut self, text: String, window: &mut Window, cx: &mut Context<Composer>) {
        self.input.update(cx, |input, cx| {
            input.set_value(text, window, cx);
            input.focus(window, cx);
        });
    }

    fn step(&mut self, by: isize, cx: &mut Context<Composer>) -> bool {
        let Some(menu) = &mut self.menu else { return false };
        menu.selected = (menu.selected as isize + by).rem_euclid(menu.items.len() as isize) as usize;
        cx.notify();
        true
    }

    /// An image on the clipboard is saved and attached; text and files paste as the input does.
    fn paste(&mut self, cx: &mut Context<Composer>) -> bool {
        let Some(item) = cx.read_from_clipboard() else { return false };
        let mut attached = false;
        for entry in item.entries() {
            match entry {
                ClipboardEntry::Image(image) => {
                    let dir = self.session.read(cx).blobs();
                    let path = dir.join(format!("{:x}.{}", image.id, image.format.extension()));
                    match std::fs::create_dir_all(&dir).and_then(|()| std::fs::write(&path, &image.bytes)) {
                        Ok(()) => self.attachments.push(path.to_string_lossy().into_owned()),
                        Err(error) => eprintln!("ade: cannot save the pasted image: {error}"),
                    }
                    attached = true;
                }
                ClipboardEntry::ExternalPaths(paths) => {
                    self.attachments.extend(paths.paths().iter().map(|path| path.to_string_lossy().into_owned()));
                    attached = true;
                }
                ClipboardEntry::String(_) => {}
            }
        }
        cx.notify();
        attached
    }

    /// Attach files, or a snap shot of a window on screen; the windows are listed each time the menu opens.
    fn render_attach(&self, cx: &mut Context<Composer>) -> impl IntoElement + use<> {
        let composer = cx.entity().downgrade();
        ui::icon_button("attach", Variant::Ghost, IconName::Plus, t!("composer.attach").to_string()).rounded_full().dropdown_menu(move |menu, _, _| {
            let picker = composer.clone();
            let mut menu = menu.item(PopupMenuItem::new(t!("composer.attach_files").to_string()).icon(AppIcon::Paperclip).on_click(move |_, _, cx| {
                let _ = picker.update(cx, |composer, cx| composer.pick_files(cx));
            }));
            let shown = crate::snap::windows();
            if !shown.is_empty() {
                menu = menu.separator().label(t!("composer.snap_window").to_string());
            }
            for target in shown {
                let composer = composer.clone();
                menu = menu.item(PopupMenuItem::new(target.label()).icon(AppIcon::Camera).on_click(move |_, window, cx| {
                    let _ = composer.update(cx, |composer, cx| composer.snap(target.clone(), window, cx));
                }));
            }
            menu
        })
    }

    /// Attaches the picture and the text of `target`, taken off the UI thread.
    fn snap(&mut self, target: crate::snap::Window, window: &mut Window, cx: &mut Context<Composer>) {
        let dir = self.session.read(cx).blobs();
        let stem = format!("snap-{}", crate::store::now_ms());
        let taken = cx.background_spawn(async move { crate::snap::take(&target, &dir, &stem) });
        cx.spawn_in(window, async move |this, cx| {
            let taken = taken.await;
            let _ = this.update_in(cx, |this, window, cx| match taken {
                Ok(paths) => this.attach(&paths, cx),
                Err(error) => window.push_notification(Notification::error(error), cx),
            });
        })
        .detach();
    }

    /// Opens the drawing dialog on the attached image `path`; its drawn copy takes the image's place.
    fn annotate(&mut self, path: String, window: &mut Window, cx: &mut Context<Composer>) {
        let out = self.session.read(cx).blobs().join(format!("annotated-{}.png", crate::store::now_ms()));
        let composer = cx.entity().downgrade();
        let replaced = path.clone();
        let opened = crate::ui::annotate::open(Path::new(&path), out, window, cx, move |drawn, _, cx| {
            let _ = composer.update(cx, |composer, cx| {
                if let Some(slot) = composer.attachments.iter_mut().find(|attached| **attached == replaced) {
                    *slot = drawn.to_string_lossy().into_owned();
                    cx.notify();
                }
            });
        });
        if let Err(error) = opened {
            window.push_notification(Notification::error(error), cx);
        }
    }

    fn pick_files(&mut self, cx: &mut Context<Composer>) {
        let picked = cx.prompt_for_paths(PathPromptOptions { files: true, directories: false, multiple: true, prompt: Some(t!("composer.attach").to_string().into()) });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = picked.await else { return };
            let _ = this.update(cx, |this, cx| this.attach(&paths, cx));
        })
        .detach();
    }

    fn questionnaire(&self, request: Value, schema: &Value, window: &mut Window, cx: &mut Context<Composer>) -> (Entity<QuestionnaireState>, Vec<Asked>) {
        let items = question_items(schema, window, cx);
        let layout = items.iter().map(|item| (item.name().clone(), item.choices().iter().map(|choice| choice.value().clone()).collect(), item.input().is_some())).collect();
        let state = cx.new(|cx| QuestionnaireState::new(items, cx).expect("the items come from distinct schema properties"));
        let fields = schema["properties"].clone();
        cx.subscribe(&state, move |this, _, event: &QuestionnaireEvent, cx| {
            if let QuestionnaireEvent::Submit(submission) = event {
                let answer = json!({"action": "accept", "content": question_content(&fields, submission)});
                let request = request.clone();
                this.session.update(cx, |session, cx| session.answer(request, answer, cx));
            }
        })
        .detach();
        (state, layout)
    }

    /// The stack above the editor, newest kind on top: the queue, a prompt too long for the context left, the agent
    /// starting, an installed agent newer than the running one.
    fn render_banners(&self, starting: bool, working: bool, usage: Option<(u64, u64)>, cx: &mut Context<Composer>) -> Vec<AnyElement> {
        let _theme = cx.theme().clone();
        let mut banners = Vec::new();
        let queued = self.drawn.queued.clone();
        if !queued.is_empty() {
            let rows = queued.iter().enumerate().map(|(ix, prompt)| {
                let send_now = ui::button(("send-queued", ix), Variant::Ghost, t!("composer.send_now").to_string()).on_click(cx.listener(move |this, _, _, cx| {
                    this.session.update(cx, |session, cx| {
                        let prompt = session.turn.queued.remove(ix);
                        session.interrupt(prompt, cx);
                    });
                }));
                let remove = ui::icon_button(("remove-queued", ix), Variant::Ghost, IconName::Close, t!("composer.remove_queued").to_string()).on_click(cx.listener(move |this, _, _, cx| {
                    this.session.update(cx, |session, cx| {
                        session.turn.queued.remove(ix);
                        cx.notify();
                    });
                }));
                let earlier = (ix > 0).then(|| {
                    ui::icon_button(("earlier-queued", ix), Variant::Ghost, IconName::ChevronUp, t!("composer.send_earlier").to_string()).on_click(cx.listener(move |this, _, _, cx| {
                        this.session.update(cx, |session, cx| {
                            session.turn.queued.swap(ix - 1, ix);
                            cx.notify();
                        });
                    }))
                });
                h_flex()
                    .gap_1()
                    .child(
                        div()
                            .id(("edit-queued", ix))
                            .test_support()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .cursor_pointer()
                            .child(prompt.text.lines().next().unwrap_or_default().to_string())
                            .on_click(cx.listener(move |this, _, window, cx| this.edit_queued(ix, window, cx))),
                    )
                    .children(earlier)
                    .child(send_now)
                    .child(remove)
            });
            // ACP has no way to steer a running turn, so Enter queues.
            let keys = if self.enter_sends { format!("Enter queues; {}Enter interrupts", crate::keys::MOD) } else { format!("{}Enter queues; the send menu interrupts", crate::keys::MOD) };
            let note = format!("Queued: each goes when a turn ends. This agent cannot steer, so {keys}.");
            banners.push(ui::Alert::new("queued", Tone::Neutral, note).icon(Icon::new(IconName::Inbox).size_4()).children(rows).into_any_element());
        }
        let prompt = prompt_tokens(&self.input.read(cx).value(), &self.attachments);
        if let Some((used, size)) = usage.filter(|(used, size)| *size > 0 && used + prompt > *size) {
            let text = format!("This prompt is about {} tokens; {} are left in the context window.", thousands(prompt), thousands(size.saturating_sub(used)));
            banners.push(ui::Alert::new("prompt-too-long", Tone::Warning, text).into_any_element());
        }
        if let Some(error) = &self.speech_error {
            banners.push(ui::Alert::new("dictation-stopped", Tone::Warning, format!("Dictation stopped: {error}")).into_any_element());
        }
        if self.drawn.tui_exited {
            banners.push(self.render_tui_exited(cx));
        }
        if starting {
            banners.push(ui::Alert::new("starting", Tone::Neutral, t!("composer.starting").to_string()).icon(Spinner::new()).into_any_element());
        }
        if let Some(limits) = self.drawn.limits.as_ref().filter(|limits| limits.reached) {
            banners.push(self.render_limit_reached(limits, cx));
        }
        if let Some((running, Some(installed))) = &self.versions
            && newer(installed, running)
            && !working
        {
            let restart = ui::button("restart-agent", Variant::Secondary, t!("composer.restart_agent").to_string())
                .on_click(cx.listener(|this, _, _, cx| this.session.update(cx, |session, cx| session.restart_agent(cx))));
            let text = format!("Version {installed} is installed; this session runs {running}.");
            banners.push(ui::Alert::new("agent-update", Tone::Info, text).icon(Icon::new(IconName::RefreshCw).size_4()).action(restart).into_any_element());
        }
        banners
    }

    /// A usage limit is reached: the window and when it resets, then switch to another account of the agent, or to
    /// another model in the model menu.
    fn render_limit_reached(&self, limits: &Limits, cx: &mut Context<Composer>) -> AnyElement {
        let text = match limits.tightest().filter(|limit| limit.resets_at > 0) {
            Some(limit) => format!("The {} usage limit is reached; it resets {}.", limit.window, resets(limit.resets_at)),
            None => "A usage limit is reached.".to_string(),
        };
        let other = self.session.read(cx).agent_settings().accounts.into_iter().chain([String::new()]).find(|account| *account != self.drawn.account);
        let switch_account = other.map(|account| {
            let shown = if account.is_empty() { "the default account".to_string() } else { account.clone() };
            ui::button("switch-account", Variant::Secondary, format!("Switch to {shown}")).on_click(cx.listener(move |this, _, _, cx| {
                this.session.update(cx, |session, cx| session.switch_account(account.clone(), cx));
            }))
        });
        let switch_model = ui::button("switch-model", Variant::Secondary, t!("composer.switch_model").to_string())
            .on_click(cx.listener(|this, _, window, cx| this.models.update(cx, |models, cx| models.show(window, cx))));
        ui::Alert::new("limit-reached", Tone::Warning, text).action(h_flex().gap_1().children(switch_account).child(switch_model)).into_any_element()
    }

    /// The usage limits next to the context meter: the window nearest its limit, and in its popover every window, the
    /// credits, and the agent's accounts to switch to.
    fn render_limits(&self, cx: &mut Context<Composer>) -> Option<AnyElement> {
        let limits = self.drawn.limits.clone();
        let account = self.drawn.account.clone();
        if limits.is_none() && account.is_empty() {
            return None;
        }
        let theme = cx.theme();
        let tightest = limits.as_ref().and_then(|limits| limits.tightest().cloned());
        let (label, spoken) = match &tightest {
            Some(limit) => {
                let reset = if limit.resets_at > 0 { format!(", resets {}", resets(limit.resets_at)) } else { String::new() };
                (format!("{:.0}% of {}", limit.used, limit.window), format!("{:.0}% of the {} limit used{reset}", limit.used, limit.window))
            }
            None => (account.clone(), format!("Account {account}")),
        };
        let trigger = Button::new("limits")
            .ghost()
            .h(CONTROL)
            .accessibility_label(spoken)
            .child(h_flex().gap_1().text_xs().text_color(theme.muted_foreground).children(tightest.map(|limit| ProgressCircle::new("limits-ring").value(limit.used as f32))).child(label));
        let session = self.session.downgrade();
        let popover = Popover::new("limits-details").anchor(Anchor::BottomRight).trigger(trigger).content(move |_, _, cx| {
            let muted = cx.theme().muted_foreground;
            let line = |label: String, value: String| h_flex().gap_4().justify_between().child(div().text_color(muted).child(label)).child(value);
            let mut body = v_flex().id("limits-details-body").test_support().w(px(260.)).gap_1().text_size(TEXT).child(div().font_semibold().child(t!("composer.usage_limits").to_string()));
            for limit in limits.iter().flat_map(|limits| &limits.windows) {
                let reset = if limit.resets_at > 0 { format!(", resets {}", resets(limit.resets_at)) } else { String::new() };
                body = body.child(line(limit.window.clone(), format!("{:.0}%{reset}", limit.used)));
            }
            if let Some(credits) = limits.as_ref().map(|limits| limits.credits.clone()).filter(|credits| !credits.is_empty()) {
                body = body.child(line("Credits".into(), credits));
            }
            let Some(session) = session.upgrade() else { return body };
            let own = session.read(cx).agent_settings();
            if own.accounts.is_empty() {
                return body;
            }
            body = body.child(div().pt_2().font_semibold().child("Account"));
            for (at, name) in std::iter::once(String::new()).chain(own.accounts).enumerate() {
                let current = name == account;
                let shown = if name.is_empty() { "Default".to_string() } else { name.clone() };
                let session = session.clone();
                body = body.child(ui::button(("limits-account", at), if current { Variant::Secondary } else { Variant::Ghost }, shown).on_click(move |_, _, cx| {
                    session.update(cx, |session, cx| session.switch_account(name.clone(), cx));
                }));
            }
            body
        });
        Some(popover.into_any_element())
    }

    /// The agent's TUI exited: Restart starts it again on its agent session, and Resume in chat moves that agent session to
    /// the agent's chat adapter when it has one on `PATH`.
    fn render_tui_exited(&self, cx: &mut Context<Composer>) -> AnyElement {
        let meta = &self.session.read(cx).meta;
        let chat = crate::agents::abilities(&meta.command).chat.filter(|chat| !meta.agent_session.is_empty() && crate::agents::program_on_path(&chat[0]));
        let chat = chat.map(|chat| {
            ui::button("resume-in-chat", Variant::Secondary, t!("composer.resume_in_chat").to_string()).on_click(cx.listener(move |this, _, _, cx| {
                this.session.update(cx, |session, cx| session.continue_in(chat.clone(), cx));
            }))
        });
        let restart =
            ui::button("restart-tui", Variant::Secondary, t!("composer.restart").to_string()).on_click(cx.listener(|this, _, _, cx| this.session.update(cx, |session, cx| session.restart_agent(cx))));
        ui::Alert::new("tui-exited", Tone::Info, t!("composer.tui_exited").to_string())
            .icon(Icon::new(IconName::SquareTerminal).size_4())
            .action(h_flex().gap_1().child(restart).children(chat))
            .into_any_element()
    }

    /// The split half of the send button: queue, interrupt, send and move on, send in the background, and the stash.
    fn render_send_menu(&self, working: bool, cx: &mut Context<Composer>) -> impl IntoElement + use<> {
        let composer = cx.entity().downgrade();
        let stash = self.drawn.stash.clone();
        ui::icon_button("send-menu", Variant::Ghost, IconName::ChevronDown, t!("composer.more_ways").to_string()).rounded_full().dropdown_menu(move |menu, _, _| {
            let item = |label: String, icon: Icon, run: fn(&mut Composer, &mut Window, &mut Context<Composer>)| {
                let composer = composer.clone();
                PopupMenuItem::new(label).icon(icon).on_click(move |_, window, cx| {
                    let _ = composer.update(cx, |composer, cx| run(composer, window, cx));
                })
            };
            let mut menu = menu
                .item(item(if working { t!("composer.queue") } else { t!("composer.send") }.into(), AppIcon::Send.into(), |this, window, cx| _ = this.send(window, cx)))
                .item(item(
                    if working { t!("composer.interrupt") } else { t!("composer.send_next") }.into(),
                    if working { Icon::from(AppIcon::Zap) } else { IconName::ArrowRight.into() },
                    Composer::interrupt,
                ))
                .item(item(t!("composer.send_background").into(), AppIcon::Layers.into(), |this, window, cx| {
                    if this.send(window, cx) {
                        cx.emit(ComposerEvent::SentNew);
                    }
                }))
                .separator()
                .item(item(t!("composer.stash").into(), AppIcon::Archive.into(), Composer::stash));
            for (ix, draft) in stash.iter().enumerate().rev() {
                let composer = composer.clone();
                let label = t!("composer.restore", draft = draft.lines().next().unwrap_or_default().chars().take(48).collect::<String>()).to_string();
                menu = menu.item(PopupMenuItem::new(label).icon(AppIcon::ArchiveRestore).on_click(move |_, window, cx| {
                    let _ = composer.update(cx, |composer, cx| composer.restore(ix, window, cx));
                }));
            }
            menu
        })
    }

    fn render_needs_you(&self, cx: &mut Context<Composer>) -> Option<AnyElement> {
        let theme = cx.theme();
        let card = v_flex().gap_2p5().p_4().rounded(theme.radius_lg).border_1().border_color(theme.input).bg(theme.popover).shadow(ui::floating_shadow(cx));
        match self.drawn.needs_you.as_ref()? {
            Event::Permission { request, title, options, .. } => {
                let buttons = options.iter().enumerate().map(|(ix, option)| {
                    let answer = json!({"outcome": {"outcome": "selected", "optionId": option.id}});
                    let request = request.clone();
                    let button = ui::button(("permission", ix), Variant::Secondary, option.name.clone()).on_click(cx.listener(move |this, _, _, cx| {
                        let (request, answer) = (request.clone(), answer.clone());
                        this.session.update(cx, |session, cx| session.answer(request, answer, cx));
                    }));
                    match option.kind.as_str() {
                        "allow_once" => button.primary(),
                        "reject_once" | "reject_always" => button.danger(),
                        _ => button.outline(),
                    }
                });
                Some(card.child(div().text_size(TEXT).font_medium().child(title.clone())).child(h_flex().gap_1().justify_end().children(buttons)).into_any_element())
            }
            Event::Question { request, message, .. } => {
                let (_, state, layout) = self.question.as_ref()?;
                let request = request.clone();
                let decline = ui::button("decline", Variant::Secondary, t!("composer.decline").to_string()).on_click(cx.listener(move |this, _, _, cx| {
                    let request = request.clone();
                    this.session.update(cx, |session, cx| session.answer(request, json!({"action": "decline"}), cx));
                }));
                Some(card.child(div().text_size(TEXT).font_medium().child(message.clone())).child(render_questionnaire(state, layout)).child(h_flex().justify_end().child(decline)).into_any_element())
            }
            _ => None,
        }
    }
}

impl Render for Composer {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Composer>) -> impl IntoElement {
        // The language can change while the composer lives; its editor keeps the placeholder it was made with.
        let placeholder = t!("composer.placeholder");
        if self.input.read(cx).presentation().placeholder().as_ref() != placeholder.as_ref() {
            self.input.update(cx, |input, cx| input.set_placeholder(placeholder.to_string(), window, cx));
        }
        let theme = cx.theme().clone();
        let Drawn { working, starting, usage, cost, last_tokens, archived, .. } = self.drawn;
        let unreachable = self.drawn.unreachable.clone();
        let needs_you = self.render_needs_you(cx);
        let banners = self.render_banners(starting, working, usage, cx);

        let menu = self.menu.as_ref().map(|menu| {
            v_flex().id("menu").test_support().p_1().rounded(theme.radius_lg).border_1().border_color(theme.border).bg(theme.popover).shadow(ui::floating_shadow(cx)).children(
                menu.items.iter().enumerate().map(|(ix, item)| {
                    h_flex()
                        .h(MENU_ROW)
                        .px_2p5()
                        .rounded(theme.radius)
                        .text_size(TEXT)
                        .when(ix == menu.selected, |this| this.bg(theme.secondary_hover))
                        .child(div().min_w_0().truncate().child(item.label.clone()))
                }),
            )
        });
        let attachments = h_flex().gap_1p5().flex_wrap().px_4().pt_3().children(self.attachments.iter().enumerate().map(|(ix, path)| {
            let name = std::path::Path::new(path).file_name().unwrap_or_default().to_string_lossy().into_owned();
            let thumbnail = image_mime(path).map(|_| img(PathBuf::from(path)).size(px(20.)).rounded(px(10.)).object_fit(ObjectFit::Cover));
            let annotate = thumbnail.is_some().then(|| {
                let path = path.clone();
                ui::icon_button(("annotate-attachment", ix), Variant::Ghost, IconName::Frame, t!("composer.draw_on", name = name.as_str()).to_string())
                    .rounded_full()
                    .on_click(cx.listener(move |this, _, window, cx| this.annotate(path.clone(), window, cx)))
            });
            let remove = ui::icon_button(("remove-attachment", ix), Variant::Ghost, IconName::Close, format!("Remove {name}")).rounded_full();
            h_flex()
                .border_1()
                .h(CONTROL)
                .gap_1()
                .pl(if thumbnail.is_some() { px(4.) } else { px(10.) })
                .pr_1()
                .rounded(CONTROL / 2.)
                .border_color(theme.border)
                .text_xs()
                .text_color(theme.muted_foreground)
                .children(thumbnail)
                .child(name)
                .children(annotate)
                .child(remove.on_click(cx.listener(move |this, _, _, cx| {
                    this.attachments.remove(ix);
                    cx.notify();
                })))
        }));
        let meter = usage.filter(|(_, size)| *size > 0).map(|(used, size)| {
            let percent = used as f32 * 100. / size as f32;
            let trigger = Button::new("context").ghost().h(CONTROL).child(
                h_flex()
                    .gap_1()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child(ProgressCircle::new("context-ring").value(percent).accessibility_label(format!("Context {percent:.0}% used")))
                    .child(format!("{} / {}", thousands(used), thousands(size))),
            );
            Popover::new("context-details").anchor(Anchor::BottomRight).trigger(trigger).content(move |_, _, cx| {
                let muted = cx.theme().muted_foreground;
                let line = |label: &str, value: String| h_flex().gap_4().justify_between().child(div().text_color(muted).child(label.to_string())).child(value);
                v_flex()
                    .id("context-details-body")
                    .test_support()
                    .w(px(240.))
                    .gap_1()
                    .text_size(TEXT)
                    .child(div().font_semibold().child(t!("composer.context_window").to_string()))
                    .child(line("Used", format!("{used} tokens ({percent:.0}%)")))
                    .child(line("Left", format!("{} tokens", size.saturating_sub(used))))
                    .child(line("Window", format!("{size} tokens")))
                    .children(cost.map(|cost| line("Session cost", format!("${cost:.3}"))))
                    .children(last_tokens.map(|tokens| line("Last turn", format!("{} in, {} out", tokens.read(), tokens.output))))
                    .children(last_tokens.filter(|tokens| tokens.cached > 0).map(|tokens| line("Cache read", format!("{} tokens", tokens.cached))))
            })
        });
        let action = if working {
            ui::icon_button("stop", Variant::Primary, IconName::Square, t!("composer.stop").to_string())
                .rounded_full()
                .on_click(cx.listener(|this, _, _, cx| this.session.update(cx, |session, cx| session.stop(cx))))
                .into_any_element()
        } else {
            let empty = self.attachments.is_empty() && self.input.read(cx).value().trim().is_empty();
            ui::icon_button("send", Variant::Primary, IconName::ArrowUp, t!("composer.send").to_string())
                .rounded_full()
                .when(empty, |button| button.bg(theme.muted).text_color(theme.muted_foreground))
                .on_click(cx.listener(|this, _, window, cx| {
                    this.send(window, cx);
                }))
                .into_any_element()
        };
        let send_menu = self.render_send_menu(working, cx);
        let limits = self.render_limits(cx);
        let narrow = self.width.get() < px(NARROW);
        let pickers: Vec<(String, String, String, PickerState)> = self.pickers.iter().map(|(option, state)| (option.id.clone(), option.name.clone(), option.category.clone(), state.clone())).collect();
        let models = self.models.clone();
        // As T3 Code lays them out: the model menu, which also picks the agent, in the box by the send button.
        let controls = move |width: Length| {
            let inside = models.clone();
            let mut under = Vec::new();
            for (id, name, category, state) in &pickers {
                // A mode's menu row carries a line of description; the kit's rows do not wrap, so the menu fits the longest.
                let menu_width = if category == "mode" { px(380.) } else { px(240.) };
                let select = Select::new(state).id(SharedString::from(format!("picker-{id}"))).small().w(width).menu_width(menu_width).appearance(false).title_prefix(format!("{name}: "));
                // Select fills its parent's height and draws its field at the top, so a row taller than the field misaligns it.
                under.push(div().h_6().child(select));
            }
            (inside, under)
        };
        let width = self.width.clone();
        let measure = canvas(
            move |bounds, window, _| {
                if (width.replace(bounds.size.width) < px(NARROW)) != (bounds.size.width < px(NARROW)) {
                    window.refresh();
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .size_full();
        let focused = self.input.read(cx).focus_handle(cx).contains_focused(window, cx);
        let (inside, under) = controls(Length::Auto);
        let inset = px(8.);
        let toolbar = h_flex()
            .relative()
            .gap_2()
            .px(inset)
            .pb(inset)
            .child(measure)
            .child(self.render_attach(cx))
            .child(div().flex_1())
            .when(!narrow, |this| this.child(inside))
            .children(self.render_dictation(cx))
            .child(SpeechButton::new(&self.speech).rounded_full().size(CONTROL_SMALL))
            .child(send_menu)
            .child(action);
        let footer = h_flex()
            .h_6()
            .gap_1()
            .px(px(10.))
            .text_color(theme.muted_foreground)
            .map(|this| {
                if !narrow {
                    return this.child(div().flex_1()).children(under);
                }
                let trigger = ui::icon_button("options", Variant::Ghost, IconName::Settings2, t!("composer.options").to_string()).rounded_full();
                this.child(Popover::new("folded-pickers").anchor(Anchor::BottomLeft).trigger(trigger).content(move |_, _, _| {
                    let (inside, under) = controls(px(220.).into());
                    v_flex().gap_1().child(inside).children(under)
                }))
                .child(div().flex_1())
            })
            .children(limits)
            .children(meter);
        // The border turns strong on hover and focus.
        let field = v_flex()
            .border_1()
            .rounded(theme.radius_lg)
            .border_color(if focused { theme.input } else { theme.border })
            .hover(|this| this.border_color(theme.input))
            .bg(theme.background)
            .when(!self.attachments.is_empty(), |this| this.child(attachments))
            .child(div().px(px(14.)).pt(px(12.)).pb_1().child(Textarea::new(&self.input).appearance(false).text_size(ui::BODY).line_height(relative(1.5))))
            .child(toolbar);
        let form = v_flex().gap_2().child(field).child(footer);
        let body = if archived {
            let unarchive = ui::button("unarchive", Variant::Secondary, t!("composer.unarchive").to_string())
                .on_click(cx.listener(|this, _, _, cx| this.session.update(cx, |session, cx| session.update_meta(|meta| meta.archived = false, cx))));
            h_flex()
                .id("read-only")
                .test_support()
                .gap_2()
                .px_4()
                .py_2p5()
                .rounded(theme.radius_lg)
                .border_1()
                .border_color(theme.border)
                .text_sm()
                .text_color(theme.muted_foreground)
                .child(div().flex_1().child(t!("composer.archived").to_string()))
                .child(unarchive)
                .into_any_element()
        } else if let Some(host) = unreachable {
            let retry =
                ui::button("reconnect", Variant::Secondary, t!("composer.retry").to_string()).on_click(cx.listener(|this, _, _, cx| this.session.update(cx, |session, cx| session.restart_agent(cx))));
            h_flex()
                .id("unreachable")
                .test_support()
                .gap_2()
                .px_4()
                .py_2p5()
                .rounded(theme.radius_lg)
                .border_1()
                .border_color(theme.border)
                .text_sm()
                .text_color(theme.muted_foreground)
                .child(div().flex_none().size_1p5().rounded_full().bg(theme.danger))
                .child(div().flex_1().child(format!("{host} is unreachable. The session keeps running there; the thread is read-only until it is back.")))
                .child(retry)
                .into_any_element()
        } else if self.collapsed && !focused && needs_you.is_none() {
            let draft = self.input.read(cx).value().lines().next().unwrap_or_default().to_string();
            let preview = if draft.is_empty() { t!("composer.ask_anything").to_string() } else { draft };
            h_flex()
                .id("collapsed-composer")
                .test_support()
                .px(px(14.))
                .py_2()
                .rounded(theme.radius_lg)
                .border_1()
                .border_color(theme.border)
                .bg(theme.secondary)
                .text_sm()
                .text_color(theme.muted_foreground)
                .cursor_text()
                .child(div().min_w_0().truncate().child(preview))
                .on_click(cx.listener(|this, _, window, cx| {
                    this.input.update(cx, |input, cx| input.focus(window, cx));
                    cx.notify();
                }))
                .into_any_element()
        } else {
            form.into_any_element()
        };

        column(v_flex().id("composer").test_support().key_context("Composer"))
            .mx_auto()
            .gap_2()
            .pt_1()
            .pb_4()
            .capture_action(cx.listener(|this, _: &MoveUp, _, cx| {
                if this.step(-1, cx) {
                    cx.stop_propagation();
                }
            }))
            .capture_action(cx.listener(|this, _: &MoveDown, _, cx| {
                if this.step(1, cx) {
                    cx.stop_propagation();
                }
            }))
            .capture_action(cx.listener(|this, action: &Enter, window, cx| {
                if this.menu.is_some() && !action.shift {
                    this.accept(window, cx);
                    cx.stop_propagation();
                }
            }))
            .capture_action(cx.listener(|this, _: &Escape, _, cx| {
                if this.menu.take().is_some() {
                    cx.notify();
                    cx.stop_propagation();
                } else if this.session.read(cx).working() {
                    this.session.update(cx, |session, cx| session.stop(cx));
                    cx.stop_propagation();
                }
            }))
            .on_action(cx.listener(|this, _: &SendInBackground, window, cx| {
                if this.send(window, cx) {
                    cx.emit(ComposerEvent::SentNew);
                }
            }))
            .capture_action(cx.listener(|this, _: &Paste, _, cx| {
                if this.paste(cx) {
                    cx.stop_propagation();
                }
            }))
            .children(needs_you)
            .children(banners)
            .children(menu)
            .child(body)
    }
}

/// The model picker's choices whose name or value contains `query`, as `@` mentions.
fn model_mentions(config: &[ConfigOption], query: &str) -> Vec<MenuItem> {
    let query = query.to_lowercase();
    let Some(option) = config.iter().find(|option| option.category == "model").filter(|_| !query.is_empty()) else { return Vec::new() };
    let matching = option.choices.iter().filter(|choice| choice.name.to_lowercase().contains(&query) || choice.value.to_lowercase().contains(&query));
    matching
        .map(|choice| MenuItem {
            label: format!("{}  model", choice.name),
            text: format!("@{}", choice.name.to_lowercase().replace(char::is_whitespace, "-")),
            chip: choice.name.clone(),
            id: format!("model:{}", choice.value),
            model: Some((option.id.clone(), choice.value.clone())),
        })
        .collect()
}

/// The other threads whose title holds `query`: picking one puts `@thread:<id>` in the prompt, which attaches its
/// transcript when sent.
fn thread_mentions(sessions: &[SessionMeta], own: &str, query: &str) -> Vec<MenuItem> {
    let query = query.to_lowercase();
    let matching = sessions.iter().filter(|meta| !query.is_empty() && meta.id != own && !meta.archived && meta.title.to_lowercase().contains(&query));
    matching
        .take(THREAD_ROWS)
        .map(|meta| MenuItem { label: format!("{}  thread", meta.title), text: format!("@thread:{}", meta.id), chip: meta.title.clone(), id: format!("thread:{}", meta.id), model: None })
        .collect()
}

/// The open pull requests whose number or title holds `query`: picking one attaches its title, body and diff.
fn pull_mentions(pulls: &[(u64, String)], query: &str) -> Vec<MenuItem> {
    let query = query.trim_start_matches('#').to_lowercase();
    let matching = pulls.iter().filter(|(number, title)| !query.is_empty() && (number.to_string().starts_with(&query) || title.to_lowercase().contains(&query)));
    matching
        .take(THREAD_ROWS)
        .map(|(number, title)| MenuItem { label: format!("#{number} {title}  pull request"), text: format!("@#{number}"), chip: format!("#{number}"), id: format!("pr:{number}"), model: None })
        .collect()
}

/// The prompt without its model chips: a mention sets the model when picked, so the agent does not need it.
fn without_model_chips(text: &str, chips: &[InlineTokenSpan]) -> String {
    let mut kept = text.to_string();
    for chip in chips.iter().rev().filter(|chip| chip.token().id().starts_with("model:")) {
        kept.replace_range(chip.range(), "");
    }
    kept
}

/// The question of a `/btw` or `/side` prompt, empty when the prompt is the command alone.
fn side_question(text: &str) -> Option<&str> {
    let rest = text.strip_prefix("/btw").or_else(|| text.strip_prefix("/side"))?;
    (rest.is_empty() || rest.starts_with(char::is_whitespace)).then(|| rest.trim_start())
}

/// A command's name, the input it takes and what it does.
fn menu_label(name: &str, command: &crate::event::Command) -> String {
    if command.hint.is_empty() {
        return format!("{name}  {}", command.description);
    }
    format!("{name} <{}>  {}", command.hint, command.description)
}

/// The version in `agent --version` output such as `agent 0.1.121`: its last word, when that starts with a digit.
pub(crate) fn model_mark(name: &str, value: &str) -> Option<&'static str> {
    let text = format!("{name} {value}").to_lowercase();
    let words: Vec<&str> = text.split(|c: char| !c.is_ascii_alphanumeric()).collect();
    MODEL_MARKS.iter().find(|(names, _)| names.iter().any(|mark| words.iter().any(|word| word.starts_with(mark)))).map(|(_, icon)| *icon)
}

fn installed_version(output: &str) -> Option<String> {
    let word = output.split_whitespace().last()?.trim_start_matches('v');
    word.starts_with(|c: char| c.is_ascii_digit()).then(|| word.to_string())
}

/// Whether version `a` is later than `b`, comparing their dotted numbers in order.
fn newer(a: &str, b: &str) -> bool {
    let numbers = |version: &str| version.split(['.', '-']).map(|part| part.parse::<u64>().unwrap_or(0)).collect::<Vec<_>>();
    numbers(a) > numbers(b)
}

/// A rough token count of a prompt: four bytes of text per token, a fixed cost per image, a file's bytes over four.
fn prompt_tokens(text: &str, attachments: &[String]) -> u64 {
    let mut tokens = text.len() as u64 / 4;
    for path in attachments {
        tokens += match image_mime(path) {
            Some(_) => IMAGE_TOKENS,
            None => std::fs::metadata(path).map_or(0, |meta| meta.len() / 4),
        };
    }
    tokens
}

/// Token counts as 950, 14k, 1.2M.
fn thousands(tokens: u64) -> String {
    match tokens {
        n if n < 1000 => n.to_string(),
        n if n < 999_500 => format!("{}k", (n + 500) / 1000),
        n => format!("{:.1}M", n as f64 / 1e6),
    }
}

/// Paths matching `query` as a subsequence, case-insensitive; shorter paths and matches in the file name first.
fn ranked<'a>(paths: impl Iterator<Item = &'a str>, query: &str) -> Vec<&'a str> {
    let query = query.to_lowercase();
    let mut matches: Vec<(usize, &str)> = paths
        .filter(|path| {
            let mut wanted = query.chars().peekable();
            for c in path.to_lowercase().chars() {
                if wanted.peek() == Some(&c) {
                    wanted.next();
                }
            }
            wanted.peek().is_none()
        })
        .map(|path| {
            let name = path.rsplit('/').next().unwrap_or(path).to_lowercase();
            let penalty = if name.contains(&query) { 0 } else { 1000 };
            (penalty + path.len(), path)
        })
        .collect();
    matches.sort();
    matches.into_iter().take(MENU_ROWS).map(|(_, path)| path).collect()
}

fn agent_mark(name: &str) -> &'static str {
    AGENT_MARKS.into_iter().find(|(known, _)| *known == name).map_or("brands/agent.svg", |(_, mark)| mark)
}

/// The composer's width and inset; thread rows take them too, so a banner lines up with the prompt field.
pub fn column<E: Styled>(element: E) -> E {
    element.w_full().max_w(px(WIDTH)).px_6()
}

/// The questions of an `elicitation/create` form schema: a property with choices is an item, and its `<name>_typed`
/// sibling, or a property with no choices, is a free-text field.
fn question_items(schema: &Value, window: &mut Window, cx: &mut App) -> Vec<QuestionnaireItemDefinition> {
    let empty = Map::new();
    let properties = schema["properties"].as_object().unwrap_or(&empty);
    let mut items = Vec::new();
    for (name, property) in properties {
        if name.strip_suffix("_typed").is_some_and(|base| properties.contains_key(base)) {
            continue;
        }
        let title = property["title"].as_str().unwrap_or(name);
        let choices = property["oneOf"].as_array().or(property["items"]["anyOf"].as_array());
        let mut item = QuestionnaireItemDefinition::new(name.clone(), title.to_string()).with_multiple(property["type"] == "array");
        if let Some(description) = property["description"].as_str() {
            item = item.with_description(description.to_string());
        }
        for choice in choices.into_iter().flatten() {
            let value = choice["const"].as_str().unwrap_or_default().to_string();
            let mut definition = QuestionnaireChoiceDefinition::new(value.clone(), choice["title"].as_str().unwrap_or(&value).to_string());
            if let Some(description) = choice["description"].as_str() {
                definition = definition.with_description(description.to_string());
            }
            item = item.with_choice(definition);
        }
        if choices.is_none() || properties.contains_key(&format!("{name}_typed")) {
            let masked = properties.get(&format!("{name}_typed")).unwrap_or(property)["writeOnly"] == true;
            let input = cx.new(|cx| gpui_kit::component::input::InputState::new(window, cx).masked(masked));
            item = item.with_input(QuestionnaireInputDefinition::new(input, "Type something"));
        }
        items.push(item);
    }
    items
}

/// The form's content as the schema names it: a choice or list of choices, a typed answer in `<name>_typed` when the
/// schema has that field.
fn question_content(properties: &Value, submission: &QuestionnaireSubmission) -> Value {
    let mut content = Map::new();
    for item in submission.items() {
        let name = item.name().to_string();
        let answer = item.answer();
        let choices: Vec<Value> = answer.choices().iter().map(|choice| json!(choice.as_ref())).collect();
        let multiple = properties[&name]["type"] == "array";
        if multiple && !choices.is_empty() {
            content.insert(name.clone(), Value::Array(choices));
        } else if let Some(choice) = choices.into_iter().next() {
            content.insert(name.clone(), choice);
        }
        if let Some(typed) = answer.freeform().filter(|typed| !typed.trim().is_empty()) {
            let typed_name = format!("{name}_typed");
            let field = if properties.get(&typed_name).is_some() { typed_name } else { name };
            content.insert(field, json!(typed.as_ref()));
        }
    }
    Value::Object(content)
}

fn render_questionnaire(state: &Entity<QuestionnaireState>, layout: &[Asked]) -> impl IntoElement {
    Questionnaire::new(state)
        .children(layout.iter().map(|(name, choices, has_input)| {
            QuestionnaireItem::new(state, name.clone())
                .child(QuestionnaireTitle::new(state, name.clone()))
                .child(QuestionnaireDescription::new(state, name.clone()))
                .when(!choices.is_empty(), |this| {
                    this.child(QuestionnaireChoices::new(state, name.clone()).children(choices.iter().map(|value| QuestionnaireChoice::new(state, name.clone(), value.clone()))))
                })
                .when(*has_input, |this| this.child(QuestionnaireInput::new(state, name.clone())))
        }))
        .child(QuestionnaireActions::new(state).child(QuestionnairePrevious::new(state)).child(QuestionnaireNext::new(state)).child(QuestionnaireSubmit::new(state)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[::core::prelude::v1::test]
    fn file_matches_rank_name_hits_and_short_paths_first() {
        let files = ["src/ui/thread.rs", "docs/thread-notes.md", "src/main.rs", "a/b/c/t/h/r/e/a/d.rs"];
        assert_eq!(ranked(files.into_iter(), "thread"), ["src/ui/thread.rs", "docs/thread-notes.md", "a/b/c/t/h/r/e/a/d.rs"]);
        assert!(ranked(files.into_iter(), "zzz").is_empty());
    }

    #[::core::prelude::v1::test]
    fn a_sent_prompt_drops_its_model_chips_and_keeps_its_file_chips() {
        use gpui_kit::component::input::InputContent;
        let content = InputContent::new("use @opus on @src/a.rs")
            .with_token(4..9, InlineToken::new("model:claude-opus", "@opus"))
            .unwrap()
            .with_token(13..22, InlineToken::new("src/a.rs", "@src/a.rs"))
            .unwrap();
        assert_eq!(without_model_chips(content.text(), content.tokens()), "use  on @src/a.rs");
    }

    #[::core::prelude::v1::test]
    fn a_command_with_input_shows_its_hint_in_the_menu() {
        let command = crate::event::Command { name: "skill:ponytail".into(), description: "Terse.".into(), hint: "[lite|full]".into(), wait_for_turn: None };
        assert_eq!(menu_label("/skill:ponytail", &command), "/skill:ponytail <[lite|full]>  Terse.");
        let bare = crate::event::Command { hint: String::new(), ..command };
        assert_eq!(menu_label("$ponytail", &bare), "$ponytail  Terse.");
    }

    #[::core::prelude::v1::test]
    fn the_installed_version_is_the_last_word_when_it_is_a_number() {
        assert_eq!(installed_version("agent 0.1.121\n").as_deref(), Some("0.1.121"));
        assert_eq!(installed_version("v2.3.0").as_deref(), Some("2.3.0"));
        assert_eq!(installed_version("usage: agent [command]"), None);
        assert!(newer("0.1.122", "0.1.121") && newer("0.10.0", "0.9.9"));
        assert!(!newer("0.1.103", "0.1.121") && !newer("0.1.121", "0.1.121"));
    }

    #[::core::prelude::v1::test]
    fn a_model_gets_its_provider_mark_from_its_name_or_id() {
        assert_eq!(model_mark("Sonnet 4.5", "claude-sonnet-4-5"), Some("brands/claude.svg"));
        assert_eq!(model_mark("GPT-5 Codex", "gpt-5-codex"), Some("brands/openai.svg"));
        assert_eq!(model_mark("o3", "openai/o3"), Some("brands/openai.svg"));
        assert_eq!(model_mark("Default", "google/gemini-2.5-pro"), Some("brands/gemini.svg"));
        assert_eq!(model_mark("Auto", "auto"), None);
    }

    #[::core::prelude::v1::test]
    fn the_agent_picker_offers_codex_on_its_own_adapter() {
        let codex = crate::agents::KNOWN.iter().find(|known| known.name == "Codex").expect("Codex is offered");
        assert!(crate::agents::speaks_codex(&codex.command_line()));
    }

    #[::core::prelude::v1::test]
    fn a_prompt_counts_four_bytes_a_token_and_a_fixed_cost_per_image() {
        assert_eq!(prompt_tokens(&"x".repeat(4000), &["/nowhere/shot.png".to_string(), "/nowhere/missing.txt".to_string()]), 1000 + IMAGE_TOKENS);
    }

    #[::core::prelude::v1::test]
    fn only_btw_and_side_as_whole_words_name_a_side_question() {
        assert_eq!(side_question("/btw why?"), Some("why?"));
        assert_eq!(side_question("/side\nwhy?"), Some("why?"));
        assert_eq!(side_question("/btw"), Some(""));
        assert_eq!(side_question("/sidebar off"), None);
        assert_eq!(side_question("see /btw"), None);
    }
}

#[cfg(test)]
pub(crate) mod gui_tests {
    use gpui_kit::test::TestWindowExt as _;
    use gpui_kit::{AnyWindowHandle, AppContext as _, Entity, TestAppContext, px, size};

    use super::Composer;
    use crate::event::{Event, Record};
    use crate::session::Session;
    use crate::store::Store;
    use crate::ui::model_picker::SwitchAgent;
    use crate::ui::{CONTROL, CONTROL_SMALL};

    /// A composer `width` wide on a session holding `events`, whose agent command does not exist.
    pub(crate) fn open(cx: &mut TestAppContext, name: &str, width: f32, events: Vec<Event>) -> (AnyWindowHandle, Entity<Composer>, Entity<Session>) {
        open_with(cx, name, width, events, |_| {})
    }

    fn open_with(cx: &mut TestAppContext, name: &str, width: f32, events: Vec<Event>, settings: impl FnOnce(&mut crate::store::Settings)) -> (AnyWindowHandle, Entity<Composer>, Entity<Session>) {
        cx.update(gpui_kit::init);
        let root = std::env::temp_dir().join(format!("ade-composer-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let mut store = Store::open(&root).unwrap();
        store.change_settings(None, settings).unwrap();
        let meta = Session::new_meta("/", vec!["/nonexistent/agent".into()]);
        let (mut log, _) = store.open_session(&meta.id).unwrap();
        let records: Vec<Record> = (0..).zip(events).map(|(seq, event)| Record { seq, at: 0, event }).collect();
        log.append(&records).unwrap();
        let store = std::rc::Rc::new(std::cell::RefCell::new(store));
        let mut views = None;
        let window = cx.open_window(size(px(width), px(600.)), |window, cx| {
            let session = cx.new(|cx| Session::open(store, meta, cx).unwrap());
            let composer = cx.new(|cx| Composer::new(session.clone(), window, cx));
            views = Some((composer.clone(), session));
            gpui_kit::base::Root::new(composer, window, cx)
        });
        let (composer, session) = views.unwrap();
        cx.update_window(window.into(), |_, window, cx| {
            window.render_frame(cx);
            window.render_frame(cx);
        })
        .unwrap();
        (window.into(), composer, session)
    }

    #[gpui_kit::test]
    fn a_stashed_draft_comes_back_and_an_archived_session_is_read_only(cx: &mut TestAppContext) {
        let (window, composer, session) = open(cx, "stash", 900., Vec::new());
        cx.update_window(window, |_, window, cx| {
            let input = composer.read(cx).input.clone();
            input.update(cx, |input, cx| input.set_value("first idea", window, cx));
            composer.update(cx, |composer, cx| composer.stash(window, cx));
            assert_eq!(session.read(cx).meta.stash, ["first idea"]);
            assert_eq!(input.read(cx).value().as_ref(), "");
            input.update(cx, |input, cx| input.set_value("second idea", window, cx));
            composer.update(cx, |composer, cx| composer.restore(0, window, cx));
            assert_eq!(input.read(cx).value().as_ref(), "first idea");
            assert_eq!(session.read(cx).meta.stash, ["second idea"]);
            session.update(cx, |session, cx| session.update_meta(|meta| meta.archived = true, cx));
        })
        .unwrap();
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            assert!(window.try_find("read-only").is_some());
            window.click("unarchive", cx);
        })
        .unwrap();
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            assert!(!session.read(cx).meta.archived && window.try_find("read-only").is_none());
        })
        .unwrap();
    }

    #[gpui_kit::test]
    fn a_session_on_an_unreachable_computer_is_read_only_until_it_is_back(cx: &mut TestAppContext) {
        let (window, _composer, session) = open(cx, "unreachable", 900., Vec::new());
        let unreachable = |up: bool, cx: &mut TestAppContext| {
            session.update(cx, |session, cx| session.push(vec![Event::Link { up }], cx));
            cx.update_window(window, |_, window, cx| {
                window.render_frame(cx);
                window.try_find("unreachable").is_some()
            })
            .unwrap()
        };
        session.update(cx, |session, cx| session.update_meta(|meta| meta.command = vec!["agent".into(), "serve".into(), "--on".into(), "studio".into()], cx));
        assert!(unreachable(false, cx));
        cx.update(|cx| {
            assert_eq!(session.read(cx).unreachable_host(), Some("studio"));
            assert!(session.read(cx).records.is_empty(), "a link event is never stored");
        });
        assert!(!unreachable(true, cx));
    }

    #[gpui_kit::test]
    fn a_secret_answer_is_masked_and_never_written_to_the_log(cx: &mut TestAppContext) {
        use gpui_kit::test::TestQueryExt as _;
        let schema = serde_json::json!({"type": "object", "properties": {"pin": {"type": "string", "title": "PIN", "writeOnly": true}}});
        let question = Event::Question { request: "q1".into(), message: "Your PIN?".into(), schema };
        let (window, _, session) = open(cx, "secret", 900., Vec::new());
        cx.update(|cx| session.update(cx, |session, cx| session.push(vec![Event::TurnStart, question], cx)));
        cx.run_until_parked();
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            assert_eq!(window.find_all_by_role(gpui_kit::Role::PasswordInput).len(), 1);
            session.update(cx, |session, cx| session.answer("q1".into(), serde_json::json!({"action": "accept", "content": {"pin": "hunter2"}}), cx));
        })
        .unwrap();
        crate::store::settle();
        let root = std::env::temp_dir().join(format!("ade-composer-secret-{}", std::process::id()));
        let mut written = String::new();
        let mut dirs = vec![root];
        while let Some(dir) = dirs.pop() {
            for entry in std::fs::read_dir(dir).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    dirs.push(path);
                } else {
                    written.push_str(&String::from_utf8_lossy(&std::fs::read(path).unwrap()));
                }
            }
        }
        assert!(!written.contains("hunter2"), "the secret is in the log");
        assert!(written.contains(crate::event::SECRET), "the placeholder is not in the log");
    }

    #[gpui_kit::test]
    fn dictation_shows_its_pill_while_recording_and_fills_the_draft(cx: &mut TestAppContext) {
        use gpui_kit::App;
        use gpui_kit::component::speech::{AudioFormat, AudioInput, AudioSink, RecognitionSession, SpeechError, SpeechRecognizer, SpeechSink, SpeechState};
        use std::cell::RefCell;
        use std::rc::Rc;

        #[derive(Clone, Default)]
        struct Fake(Rc<RefCell<(Option<SpeechSink>, Option<AudioSink>)>>);
        struct Session;
        impl RecognitionSession for Session {
            fn push_audio(&mut self, _: &[i16], _: &mut App) {}
            fn finish(&mut self, _: &mut App) {}
        }
        impl SpeechRecognizer for Fake {
            fn start(&self, sink: SpeechSink, _: &mut App) -> Result<Box<dyn RecognitionSession>, SpeechError> {
                self.0.borrow_mut().0 = Some(sink);
                Ok(Box::new(Session))
            }
        }
        impl AudioInput for Fake {
            fn start(&self, _: AudioFormat, sink: AudioSink, _: &mut App) -> Result<gpui_kit::Subscription, SpeechError> {
                self.0.borrow_mut().1 = Some(sink);
                Ok(gpui_kit::Subscription::new(|| {}))
            }
        }

        let (window, composer, _) = open(cx, "dictation", 900., Vec::new());
        let fake = Fake::default();
        cx.update_window(window, |_, window, cx| {
            let speech = cx.new(|cx| SpeechState::new(cx).recognizer(fake.clone()).input(fake.clone()));
            composer.update(cx, |composer, cx| composer.use_speech(speech.clone(), window, cx));
            speech.update(cx, |speech, cx| speech.start(cx));
        })
        .unwrap();
        cx.update(|cx| {
            let (sink, audio) = fake.0.borrow().clone();
            sink.clone().unwrap().ready(cx);
            audio.unwrap().push(vec![i16::MAX / 2; 2_560], cx);
            sink.unwrap().hypothesis("fix the build", cx);
        });
        cx.run_until_parked();
        let pill = |cx: &mut TestAppContext| {
            cx.update_window(window, |_, window, cx| {
                window.render_frame(cx);
                window.try_find("dictation").is_some()
            })
            .unwrap()
        };
        assert!(pill(cx), "the pill shows while recording");
        cx.update(|cx| composer.update(cx, |composer, cx| composer.speech.update(cx, |speech, cx| speech.stop(cx))));
        cx.update(|cx| {
            let sink = fake.0.borrow().0.clone().unwrap();
            sink.phrase("fix the build", cx);
            sink.finish(cx);
        });
        cx.run_until_parked();
        assert!(!pill(cx), "no pill, so no meter frames, once dictation ends");
        assert_eq!(cx.update(|cx| composer.read(cx).input.read(cx).value().to_string()), "fix the build ");
    }

    #[gpui_kit::test]
    fn clicking_the_context_meter_opens_its_details(cx: &mut TestAppContext) {
        let (window, _, _) = open(cx, "meter", 900., vec![Event::Usage { used: 1000, size: 200_000, cost: Some(0.01) }]);
        cx.update_window(window, |_, window, cx| {
            window.click("context", cx);
            window.render_frame(cx);
            assert!(window.try_find("context-details-body").is_some());
        })
        .unwrap();
    }

    #[gpui_kit::test]
    fn a_recorded_codex_rate_limit_shows_its_use_and_reset_by_the_context_meter(cx: &mut TestAppContext) {
        let line = include_str!("../../tests/codex-limits-transcript.jsonl").lines().next().unwrap();
        let update: serde_json::Value = serde_json::from_str(line.split_once(' ').unwrap().1).unwrap();
        let limits = crate::agents::codex::limits(&update["params"]["rateLimits"]);
        let (window, _, _) = open(cx, "limits", 900., vec![Event::Usage { used: 1000, size: 200_000, cost: None }, Event::Limits { limits }]);
        cx.update_window(window, |_, window, cx| {
            let spoken = format!("82% of the 30d limit used, resets {}", super::resets(1798876275));
            assert_eq!(window.find("limits").label(), Some(spoken.as_str()));
            window.click("limits", cx);
            window.render_frame(cx);
            assert!(window.try_find("limits-details-body").is_some());
        })
        .unwrap();
    }

    #[gpui_kit::test]
    fn icon_buttons_are_control_small_square_and_labeled_buttons_control_high(cx: &mut TestAppContext) {
        let (window, _, _) = open(cx, "button-sizes", 900., vec![Event::Usage { used: 1000, size: 200_000, cost: Some(0.01) }]);
        cx.update_window(window, |_, window, _| {
            for button in ["send", "attach"] {
                assert_eq!(window.find(button).bounds().size, size(CONTROL_SMALL, CONTROL_SMALL), "{button}");
            }
            assert_eq!(window.find("context").bounds().size.height, CONTROL);
        })
        .unwrap();
    }
    #[gpui_kit::test]
    fn a_narrow_composer_folds_its_pickers_into_one_menu(cx: &mut TestAppContext) {
        let (narrow, _, _) = open(cx, "narrow", 480., Vec::new());
        cx.update_window(narrow, |_, window, _| assert!(window.try_find("options").is_some())).unwrap();
        let (wide, _, _) = open(cx, "wide", 900., Vec::new());
        cx.update_window(wide, |_, window, _| assert!(window.try_find("options").is_none())).unwrap();
    }

    #[gpui_kit::test]
    fn the_model_picker_sits_by_the_send_button_and_holds_the_mode_and_the_agent(cx: &mut TestAppContext) {
        let option = |category: &str| crate::event::ConfigOption { id: category.into(), name: category.into(), category: category.into(), current: "a".into(), ..Default::default() };
        let (window, _, _) = open(cx, "model-in-box", 900., vec![Event::Config { options: vec![option("model"), option("mode")] }]);
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            let (send, model) = (window.find("send").bounds(), window.find("picker-model").bounds());
            assert!(model.top() < send.bottom() && send.top() < model.bottom(), "the model picker at {model:?} is not in the send button's row at {send:?}");
            assert!(window.try_find("picker-mode").is_none(), "the mode has a second picker under the box");
            assert!(window.try_find("picker-agent").is_none(), "the agent has a second picker under the box");
        })
        .unwrap();
    }

    #[gpui_kit::test]
    fn picking_a_file_from_the_at_menu_leaves_a_chip(cx: &mut TestAppContext) {
        let (window, composer, _) = open(cx, "chip", 900., Vec::new());
        cx.update_window(window, |_, window, cx| {
            composer.update(cx, |composer, _| composer.files = Some(vec!["README.md".into(), "src/main.rs".into()]));
            let input = composer.read(cx).input.clone();
            input.update(cx, |input, cx| input.focus(window, cx));
        })
        .unwrap();
        cx.simulate_input(window, "look @mai");
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            window.press("enter", cx);
            window.render_frame(cx);
            let input = composer.read(cx).input.read(cx);
            assert_eq!(input.value().as_ref(), "look @src/main.rs ");
            assert_eq!((input.tokens()[0].token().id().as_ref(), input.tokens()[0].token().label().as_ref()), ("src/main.rs", "main.rs"));
        })
        .unwrap();
    }

    #[cfg(unix)]
    #[gpui_kit::test]
    fn picking_a_pull_request_from_the_at_menu_attaches_its_title_body_and_diff(cx: &mut TestAppContext) {
        use std::os::unix::fs::PermissionsExt as _;
        cx.executor().allow_parking();
        let (window, composer, _) = open(cx, "at-pr", 900., Vec::new());
        let gh = std::env::temp_dir().join(format!("ade-composer-at-pr-{}/gh", std::process::id()));
        let script = r#"#!/bin/sh
case "$1 $2" in
  "pr list") echo '[{"number": 12, "title": "Fix the login redirect"}, {"number": 13, "title": "Add dark mode"}]' ;;
  "pr view") echo '{"title": "Fix the login redirect", "body": "Safari drops the cookie."}' ;;
  "pr diff") printf -- '--- a/login.rs
+++ b/login.rs
' ;;
esac
"#;
        std::fs::write(&gh, script).unwrap();
        std::fs::set_permissions(&gh, std::fs::Permissions::from_mode(0o755)).unwrap();
        cx.update_window(window, |_, window, cx| {
            composer.update(cx, |composer, _| (composer.files, composer.gh) = (Some(Vec::new()), gh.to_string_lossy().into_owned()));
            let input = composer.read(cx).input.clone();
            input.update(cx, |input, cx| input.focus(window, cx));
        })
        .unwrap();
        cx.simulate_input(window, "see @login");
        let listed = |cx: &mut TestAppContext| cx.update(|cx| composer.read(cx).menu.as_ref().map(|menu| menu.items.iter().map(|item| item.id.clone()).collect::<Vec<_>>()));
        crate::workspace::test_support::wait_for("the pull requests", || {
            cx.run_until_parked();
            listed(cx).is_some()
        });
        assert_eq!(listed(cx), Some(vec!["pr:12".to_string()]));
        cx.update_window(window, |_, window, cx| window.press("enter", cx)).unwrap();
        crate::workspace::test_support::wait_for("the attachment", || {
            cx.run_until_parked();
            cx.update(|cx| !composer.read(cx).attachments.is_empty())
        });
        let attached = cx.update(|cx| composer.read(cx).attachments.clone());
        let text = std::fs::read_to_string(&attached[0]).unwrap();
        assert_eq!(text, "# Pull request #12: Fix the login redirect\n\nSafari drops the cookie.\n\n```diff\n--- a/login.rs\n+++ b/login.rs\n```\n");
        assert_eq!(cx.update(|cx| composer.read(cx).input.read(cx).value().to_string()), "see @#12 ");
    }

    #[gpui_kit::test]
    fn a_hidden_skill_is_left_out_of_the_slash_and_dollar_menus(cx: &mut TestAppContext) {
        let skill = |name: &str| crate::event::Command { name: format!("skill:{name}"), description: String::new(), hint: String::new(), wait_for_turn: None };
        let commands = vec![skill("review"), skill("ponytail")];
        let (window, composer, _) = open_with(cx, "hidden-skill", 900., vec![Event::Commands { commands, transcript: None }], |settings| settings.hidden_skills = vec!["ponytail".into()]);
        let input = cx.update(|cx| composer.read(cx).input.clone());
        for (typed, shown) in [("/skill", "/skill:review"), ("$", "$review")] {
            cx.update_window(window, |_, window, cx| {
                input.update(cx, |input, cx| input.set_value("", window, cx));
                input.update(cx, |input, cx| input.focus(window, cx));
            })
            .unwrap();
            cx.simulate_input(window, typed);
            cx.update(|cx| {
                let chips: Vec<String> = composer.read(cx).menu.as_ref().unwrap().items.iter().map(|item| item.chip.clone()).collect();
                assert_eq!(chips, [shown], "after {typed}");
            });
        }
    }

    #[gpui_kit::test]
    fn a_prompt_sent_during_a_turn_queues_and_goes_when_the_turn_ends_unless_stopped(cx: &mut TestAppContext) {
        let (window, composer, session) = open(cx, "held", 900., Vec::new());
        cx.update_window(window, |_, window, cx| {
            session.update(cx, |session, cx| session.push(vec![Event::TurnStart], cx));
            let input = composer.read(cx).input.clone();
            input.update(cx, |input, cx| input.focus(window, cx));
        })
        .unwrap();
        cx.simulate_input(window, "and then this");
        cx.update_window(window, |_, window, cx| {
            composer.update(cx, |composer, cx| composer.send(window, cx));
            assert_eq!(session.read(cx).turn.queued.len(), 1);
            assert_eq!(composer.read(cx).input.read(cx).value().as_ref(), "");
        })
        .unwrap();
        // The composer copies the session when it notifies, which lands when the update above ends.
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            assert!(window.try_find(("edit-queued", 0usize)).is_some());
            session.update(cx, |session, cx| session.push(vec![Event::TurnEnd { stop_reason: "end_turn".into(), tokens: None }], cx));
        })
        .unwrap();
        cx.run_until_parked();
        let sent = |cx: &gpui_kit::App, text: &str| session.read(cx).records.iter().filter(|record| matches!(&record.event, Event::User { text: sent, .. } if sent == text)).count();
        cx.update(|cx| {
            assert!(session.read(cx).turn.queued.is_empty());
            assert_eq!(sent(cx, "and then this"), 1);
        });

        // A turn ended with Stop holds the queue.
        session.update(cx, |session, cx| {
            session.push(vec![Event::TurnStart], cx);
            session.send("later".into(), Vec::new(), cx);
            session.stop(cx);
            session.push(vec![Event::TurnEnd { stop_reason: "cancelled".into(), tokens: None }], cx);
        });
        cx.update(|cx| assert_eq!((session.read(cx).turn.queued.len(), sent(cx, "later")), (1, 0)));
    }

    #[cfg(unix)]
    #[gpui_kit::test]
    fn picking_an_agent_before_the_first_prompt_replaces_the_warm_one(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        cx.update(gpui_kit::init);
        let root = std::env::temp_dir().join(format!("ade-composer-pick-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let picked = root.join("picked.sh");
        std::fs::write(
            &picked,
            r#"read -r line; echo '{"jsonrpc":"2.0","id":1,"result":{"protocolVersion":1,"agentInfo":{"name":"picked","version":"picked"}}}'
read -r line; echo '{"jsonrpc":"2.0","id":2,"result":{"sessionId":"picked"}}'
cat > /dev/null
"#,
        )
        .unwrap();
        let picked = format!("sh {}", picked.display());
        let store = std::rc::Rc::new(std::cell::RefCell::new(Store::open(&root.join("store")).unwrap()));
        let meta = Session::new_meta(&root.to_string_lossy(), crate::fake::command());
        let mut views = None;
        cx.open_window(size(px(900.), px(600.)), |window, cx| {
            let session = cx.new(|cx| Session::open(store, meta, cx).unwrap());
            let composer = cx.new(|cx| Composer::new(session.clone(), window, cx));
            views = Some((composer.clone(), session));
            gpui_kit::base::Root::new(composer, window, cx)
        });
        let (composer, session) = views.unwrap();
        let wait = |cx: &mut TestAppContext, what: &str, done: &dyn Fn(&Session) -> bool| {
            crate::workspace::test_support::wait_for(what, || {
                // The session takes in the agent's events once a frame's timer fires.
                cx.executor().advance_clock(std::time::Duration::from_secs(1));
                cx.run_until_parked();
                cx.update(|cx| done(session.read(cx)))
            })
        };
        session.update(cx, |session, cx| session.warm(cx));
        wait(cx, "the warm agent", &|session| session.agent_version == "0.0.0" && session.agent_pid().is_some());
        let warm = cx.update(|cx| session.read(cx).agent_pid().unwrap()) as i32;

        let models = cx.update(|cx| composer.read(cx).models.clone());
        models.update(cx, |_, cx| cx.emit(SwitchAgent { command: picked.split(' ').map(String::from).collect(), model: None }));
        wait(cx, "the picked agent", &|session| session.agent_version == "picked" && session.agent_pid().is_some());
        cx.update(|cx| assert_eq!(session.read(cx).meta.command.join(" "), picked));
        crate::workspace::test_support::wait_for("the warm agent to end", || unsafe { libc::kill(warm, 0) } == -1);
        session.update(cx, |session, cx| _ = session.close(cx));
    }
}
