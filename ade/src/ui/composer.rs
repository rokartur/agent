//! The composer: the banner stack, the prompt with `@` file and model chips, `/` commands and `$` skills, attachments,
//! the pickers and the context meter.

use std::cell::Cell;
use std::path::PathBuf;
use std::process::Command;
use std::rc::Rc;

use gpui_kit::base::TestSupportExt as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Enter, Escape, InlineToken, InlineTokenSpan, InputEvent, MoveDown, MoveUp, Paste, Textarea, TextareaState};
use gpui_kit::component::popover::Popover;
use gpui_kit::component::progress::ProgressCircle;
use gpui_kit::component::questionnaire::{
    Questionnaire, QuestionnaireActions, QuestionnaireChoice, QuestionnaireChoiceDefinition, QuestionnaireChoices, QuestionnaireDescription, QuestionnaireEvent, QuestionnaireInput,
    QuestionnaireInputDefinition, QuestionnaireItem, QuestionnaireItemDefinition, QuestionnaireNext, QuestionnairePrevious, QuestionnaireState, QuestionnaireSubmission, QuestionnaireSubmit,
    QuestionnaireTitle,
};
use gpui_kit::component::searchable_list::{SearchableListItem, SearchableVec};
use gpui_kit::component::select::{Select, SelectEvent, SelectState};
use gpui_kit::component::spinner::Spinner;
use gpui_kit::component::{ActiveTheme as _, Icon, IconName, IndexPath, Sizable as _, StyledExt as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use serde_json::{Map, Value, json};

use crate::event::{ConfigOption, Event};
use crate::session::{Session, default_command, image_mime};
use crate::ui::linear::{self, CONTROL, CONTROL_SMALL, MENU_ROW, TEXT};

/// How many matches the `@` and `/` menu shows.
const MENU_ROWS: usize = 8;
/// Below this width the pickers fold into one menu.
const NARROW: f32 = 560.;
/// What one attached image costs in context, roughly: the usual size of an image block in tokens.
const IMAGE_TOKENS: u64 = 1600;

/// Agents the picker offers when their command is on `PATH`: ACP agents and the command line that starts each.
const KNOWN_AGENTS: [(&str, &[&str]); 4] = [("agent", &["agent", "acp"]), ("Gemini CLI", &["gemini", "--experimental-acp"]), ("OpenCode", &["opencode", "acp"]), ("Claude Code", &["claude-code-acp"])];

pub struct Composer {
    session: Entity<Session>,
    pub input: Entity<TextareaState>,
    attachments: Vec<String>,
    agents: Entity<SelectState<SearchableVec<Pick>>>,
    pickers: Vec<(ConfigOption, Entity<SelectState<SearchableVec<Pick>>>)>,
    files: Option<Vec<String>>,
    loading_files: bool,
    menu: Option<Menu>,
    question: Option<(Value, Entity<QuestionnaireState>, Vec<Asked>)>,
    /// A prompt sent while a turn runs: it stays in the editor and goes when the turn ends.
    held: bool,
    /// The running agent's version and, once `--version` answered, the one installed on `PATH`.
    versions: Option<(String, Option<String>)>,
    /// The composer's width at the last paint, which decides whether the pickers fold.
    width: Rc<Cell<Pixels>>,
    _subscriptions: Vec<Subscription>,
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

/// Asks the window to replace the session with a new one that runs this agent command.
pub struct SwitchAgent(pub Vec<String>);

impl EventEmitter<SwitchAgent> for Composer {}

#[derive(Clone)]
struct Pick {
    value: String,
    name: SharedString,
}

impl SearchableListItem for Pick {
    type Value = String;

    fn title(&self) -> SharedString {
        self.name.clone()
    }

    fn value(&self) -> &String {
        &self.value
    }
}

impl Composer {
    pub fn new(session: Entity<Session>, window: &mut Window, cx: &mut Context<Composer>) -> Composer {
        let input = cx.new(|cx| TextareaState::new(window, cx).auto_grow(1, 12).submit_on_enter(true).placeholder("Ask the agent. @ adds a file or a model, / runs a command, $ a skill."));
        let command = session.read(cx).meta.command.clone();
        let agents: Vec<Pick> = KNOWN_AGENTS.iter().filter(|(_, command)| on_path(command[0])).map(|(name, command)| Pick { value: command.join(" "), name: SharedString::new_static(name) }).collect();
        let selected = agents.iter().position(|pick| pick.value == command.join(" ")).map(|row| IndexPath::default().row(row));
        let agents = cx.new(|cx| SelectState::new(SearchableVec::new(agents), selected, window, cx));
        let subscriptions = vec![
            cx.subscribe_in(&input, window, Composer::on_input),
            cx.subscribe(&agents, |_, _, event: &SelectEvent<SearchableVec<Pick>>, cx| {
                if let SelectEvent::Confirm(Some(command)) = event {
                    cx.emit(SwitchAgent(command.split(' ').map(String::from).collect()));
                }
            }),
            cx.observe_in(&session, window, |this, _, window, cx| this.sync(window, cx)),
        ];
        let mut composer = Composer {
            session,
            input,
            attachments: Vec::new(),
            agents,
            pickers: Vec::new(),
            files: None,
            loading_files: false,
            menu: None,
            question: None,
            held: false,
            versions: None,
            width: Rc::new(Cell::new(px(f32::MAX))),
            _subscriptions: subscriptions,
        };
        composer.sync(window, cx);
        composer
    }

    /// Rebuilds the pickers when the agent's options change and the question card when a new question comes, sends a
    /// held prompt once the turn ends, and checks the installed agent's version against the running one.
    fn sync(&mut self, window: &mut Window, cx: &mut Context<Composer>) {
        let session = self.session.read(cx);
        let config = session.config.clone();
        let open = session.needs_you().cloned();
        let working = session.working();
        let running = session.agent_version.clone();
        if !running.is_empty() && self.versions.as_ref().is_none_or(|(checked, _)| *checked != running) {
            self.check_version(running, cx);
        }
        if self.held && !working {
            self.held = false;
            self.send(window, cx);
        }
        let shown: Vec<&ConfigOption> = self.pickers.iter().map(|(option, _)| option).collect();
        if shown != config.iter().collect::<Vec<_>>() {
            self.pickers = config.into_iter().map(|option| self.picker(option, window, cx)).collect();
        }
        match open {
            Some(Event::Question { request, schema, .. }) if self.question.as_ref().is_none_or(|(asked, ..)| *asked != request) => {
                let (state, layout) = self.questionnaire(request.clone(), &schema, window, cx);
                self.question = Some((request, state, layout));
            }
            Some(Event::Question { .. }) => {}
            _ => self.question = None,
        }
        cx.notify();
    }

    fn picker(&self, option: ConfigOption, window: &mut Window, cx: &mut Context<Composer>) -> (ConfigOption, Entity<SelectState<SearchableVec<Pick>>>) {
        let picks: Vec<Pick> = option.choices.iter().map(|choice| Pick { value: choice.value.clone(), name: choice.name.clone().into() }).collect();
        let selected = picks.iter().position(|pick| pick.value == option.current).map(|row| IndexPath::default().row(row));
        let state = cx.new(|cx| SelectState::new(SearchableVec::new(picks), selected, window, cx).searchable(option.choices.len() > 8));
        let id = option.id.clone();
        cx.subscribe(&state, move |this, _, event: &SelectEvent<SearchableVec<Pick>>, cx| {
            if let SelectEvent::Confirm(Some(value)) = event {
                this.session.update(cx, |session, cx| session.set_option(&id, value.clone(), cx));
            }
        })
        .detach();
        (option, state)
    }

    /// Focuses the picker of the ACP category `category`, or the agent picker for `agent`.
    pub fn focus_picker(&self, category: &str, window: &mut Window, cx: &mut Context<Composer>) {
        let picker = if category == "agent" { Some(&self.agents) } else { self.pickers.iter().find(|(option, _)| option.category == category).map(|(_, state)| state) };
        if let Some(picker) = picker {
            picker.update(cx, |picker, cx| picker.focus(window, cx));
        }
    }

    fn on_input(&mut self, _: &Entity<TextareaState>, event: &InputEvent, window: &mut Window, cx: &mut Context<Composer>) {
        match event {
            InputEvent::Change => self.update_menu(cx),
            InputEvent::PressEnter { shift: false, .. } if self.menu.is_none() => self.send(window, cx),
            _ => {}
        }
    }

    pub fn send(&mut self, window: &mut Window, cx: &mut Context<Composer>) {
        let input = self.input.read(cx);
        let text = without_model_chips(&input.value(), input.tokens()).trim().to_string();
        if text.is_empty() && self.attachments.is_empty() {
            return;
        }
        if self.session.read(cx).working() {
            self.held = true;
            cx.notify();
            return;
        }
        let attachments = std::mem::take(&mut self.attachments);
        self.session.update(cx, |session, cx| session.send(text, attachments, cx));
        self.input.update(cx, |input, cx| input.set_value("", window, cx));
        self.menu = None;
        cx.notify();
    }

    fn update_menu(&mut self, cx: &mut Context<Composer>) {
        let input = self.input.read(cx);
        let text = input.value().to_string();
        let cursor = input.cursor().min(text.len());
        let start = text[..cursor].rfind(char::is_whitespace).map_or(0, |at| at + 1);
        let token = &text[start..cursor];
        let session = self.session.read(cx);
        let items: Vec<MenuItem> = if let Some(query) = token.strip_prefix('@') {
            let Some(files) = &self.files else {
                self.load_files(cx);
                return;
            };
            let mut items = model_mentions(&session.config, query);
            for path in ranked(files.iter().map(String::as_str), query) {
                let name = path.rsplit('/').next().unwrap_or(path).to_string();
                items.push(MenuItem { label: path.to_string(), text: format!("@{path}"), chip: name, id: path.to_string(), model: None });
            }
            items.truncate(MENU_ROWS);
            items
        } else if let Some(query) = token.strip_prefix('/').filter(|_| start == 0) {
            let query = query.to_lowercase();
            let commands = session.commands.iter().filter(|command| command.name.to_lowercase().contains(&query)).take(MENU_ROWS);
            commands
                .map(|command| {
                    let text = format!("/{}", command.name);
                    MenuItem { label: format!("{text}  {}", command.description), chip: text.clone(), id: text.clone(), text, model: None }
                })
                .collect()
        } else if let Some(query) = token.strip_prefix('$').filter(|_| start == 0) {
            let query = query.to_lowercase();
            let skills = session.commands.iter().filter_map(|command| Some((command.name.strip_prefix("skill:")?, command))).filter(|(skill, _)| skill.to_lowercase().contains(&query));
            skills
                .take(MENU_ROWS)
                .map(|(skill, command)| {
                    let text = format!("/{}", command.name);
                    MenuItem { label: format!("${skill}  {}", command.description), chip: format!("${skill}"), id: text.clone(), text, model: None }
                })
                .collect()
        } else {
            Vec::new()
        };
        self.menu = (!items.is_empty()).then_some(Menu { range: start..cursor, items, selected: 0 });
        cx.notify();
    }

    /// `git ls-files` of the session's directory, once, off the UI thread.
    fn load_files(&mut self, cx: &mut Context<Composer>) {
        if self.loading_files {
            return;
        }
        self.loading_files = true;
        let cwd = self.session.read(cx).meta.cwd.clone();
        let listing = cx.background_spawn(async move { Command::new("git").args(["ls-files", "--cached", "--others", "--exclude-standard"]).current_dir(cwd).output() });
        cx.spawn(async move |this, cx| {
            let files = match listing.await {
                Ok(output) if output.status.success() => String::from_utf8_lossy(&output.stdout).lines().map(String::from).collect(),
                _ => Vec::new(),
            };
            let _ = this.update(cx, |this, cx| {
                this.files = Some(files);
                this.update_menu(cx);
            });
        })
        .detach();
    }

    /// Replaces the token at the cursor with the picked item's chip and a space; a model mention also sets the model.
    fn accept(&mut self, window: &mut Window, cx: &mut Context<Composer>) {
        let Some(mut menu) = self.menu.take() else { return };
        let item = menu.items.swap_remove(menu.selected);
        let chip = InlineToken::new(item.id, item.text).with_label(item.chip);
        self.input.update(cx, |input, cx| {
            if input.replace_range_with_token(menu.range, chip, window, cx).is_ok() {
                input.replace(" ", window, cx);
            }
        });
        if let Some((option, value)) = item.model {
            self.session.update(cx, |session, cx| session.set_option(&option, value, cx));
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

    fn pick_files(&mut self, cx: &mut Context<Composer>) {
        let picked = cx.prompt_for_paths(PathPromptOptions { files: true, directories: false, multiple: true, prompt: Some("Attach".into()) });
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

    /// The stack above the editor, newest kind on top: a held prompt, a prompt too long for the context left, the agent
    /// starting, an installed agent newer than the running one.
    fn render_banners(&self, starting: bool, working: bool, usage: Option<(u64, u64)>, cx: &mut Context<Composer>) -> Vec<AnyElement> {
        let theme = cx.theme();
        let banner = || linear::hairline(h_flex().gap_2().px_3().py_2().rounded(theme.radius).border_color(theme.border).bg(theme.popover).text_size(TEXT));
        let mut banners = Vec::new();
        if self.held {
            let cancel = Button::new("cancel-held").xsmall().ghost().label("Cancel").on_click(cx.listener(|this, _, _, cx| {
                this.held = false;
                cx.notify();
            }));
            banners.push(banner().child(Icon::new(IconName::Inbox).small()).child(div().flex_1().child("Sends when the agent finishes this turn")).child(cancel).into_any_element());
        }
        let prompt = prompt_tokens(&self.input.read(cx).value(), &self.attachments);
        if let Some((used, size)) = usage.filter(|(used, size)| *size > 0 && used + prompt > *size) {
            let text = format!("This prompt is about {} tokens; {} are left in the context window.", thousands(prompt), thousands(size.saturating_sub(used)));
            banners.push(banner().text_color(theme.warning).child(Icon::new(IconName::TriangleAlert).small()).child(text).into_any_element());
        }
        if starting {
            banners.push(banner().text_color(theme.muted_foreground).child(Spinner::new().xsmall()).child("Starting the agent").into_any_element());
        }
        if let Some((running, Some(installed))) = &self.versions
            && newer(installed, running)
            && !working
        {
            let restart =
                Button::new("restart-agent").xsmall().outline().label("Restart agent").on_click(cx.listener(|this, _, _, cx| this.session.update(cx, |session, cx| session.restart_agent(cx))));
            let text = format!("Version {installed} is installed; this session runs {running}.");
            banners.push(banner().child(Icon::new(IconName::RefreshCw).small()).child(div().flex_1().child(text)).child(restart).into_any_element());
        }
        banners
    }

    fn render_needs_you(&self, cx: &mut Context<Composer>) -> Option<AnyElement> {
        let theme = cx.theme();
        let card = linear::hairline(v_flex().gap_2p5().p_4().rounded(theme.radius_lg).border_color(theme.ring).bg(theme.popover).shadow(linear::popover_shadow()));
        match self.session.read(cx).needs_you()? {
            Event::Permission { request, title, options, .. } => {
                let buttons = options.iter().enumerate().map(|(ix, option)| {
                    let answer = json!({"outcome": {"outcome": "selected", "optionId": option.id}});
                    let request = request.clone();
                    let button = Button::new(("permission", ix)).small().label(option.name.clone()).on_click(cx.listener(move |this, _, _, cx| {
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
                let decline = Button::new("decline").small().outline().label("Decline").on_click(cx.listener(move |this, _, _, cx| {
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
        let theme = cx.theme().clone();
        let session = self.session.read(cx);
        let working = session.working();
        let usage = session.usage;
        let cost = session.cost;
        let last_tokens = session.last_tokens;
        let agent_fixed = session.has_agent();
        let starting = session.starting();
        let needs_you = self.render_needs_you(cx);
        let banners = self.render_banners(starting, working, usage, cx);

        let menu = self.menu.as_ref().map(|menu| {
            linear::hairline(v_flex().id("menu").test_support().p_1().rounded(theme.radius_lg).border_color(theme.border).bg(theme.popover).shadow(linear::popover_shadow())).children(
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
        let attachments = h_flex().gap_1p5().flex_wrap().px_2p5().pt_2p5().children(self.attachments.iter().enumerate().map(|(ix, path)| {
            let name = std::path::Path::new(path).file_name().unwrap_or_default().to_string_lossy().into_owned();
            let thumbnail = image_mime(path).map(|_| img(PathBuf::from(path)).size(px(20.)).rounded(px(10.)).object_fit(ObjectFit::Cover));
            let remove = Button::new(("remove-attachment", ix)).xsmall().ghost().rounded(px(10.)).icon(IconName::Close).accessibility_label(format!("Remove {name}"));
            linear::hairline(h_flex())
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
                .child(remove.on_click(cx.listener(move |this, _, _, cx| {
                    this.attachments.remove(ix);
                    cx.notify();
                })))
        }));
        let meter = usage.filter(|(_, size)| *size > 0).map(|(used, size)| {
            let percent = used as f32 * 100. / size as f32;
            let trigger = Button::new("context").ghost().small().h(CONTROL_SMALL).rounded(CONTROL_SMALL / 2.).child(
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
                    .child(div().font_semibold().child("Context window"))
                    .child(line("Used", format!("{used} tokens ({percent:.0}%)")))
                    .child(line("Left", format!("{} tokens", size.saturating_sub(used))))
                    .child(line("Window", format!("{size} tokens")))
                    .children(cost.map(|cost| line("Session cost", format!("${cost:.3}"))))
                    .children(last_tokens.map(|tokens| line("Last turn", format!("{} in, {} out", tokens.read(), tokens.output))))
                    .children(last_tokens.filter(|tokens| tokens.cached > 0).map(|tokens| line("Cache read", format!("{} tokens", tokens.cached))))
            })
        });
        let action = if working {
            Button::new("stop")
                .bg(theme.secondary_hover)
                .rounded(CONTROL_SMALL / 2.)
                .with_size(CONTROL_SMALL)
                .icon(IconName::Square)
                .accessibility_label("Stop")
                .on_click(cx.listener(|this, _, _, cx| this.session.update(cx, |session, cx| session.cancel(cx))))
                .into_any_element()
        } else {
            Button::new("send")
                .bg(theme.secondary_hover)
                .rounded(CONTROL_SMALL / 2.)
                .with_size(CONTROL_SMALL)
                .icon(IconName::ArrowUp)
                .accessibility_label("Send")
                .on_click(cx.listener(|this, _, window, cx| this.send(window, cx)))
                .into_any_element()
        };
        let narrow = self.width.get() < px(NARROW);
        let pickers: Vec<(String, String, PickerState)> = self.pickers.iter().map(|(option, state)| (option.id.clone(), option.name.clone(), state.clone())).collect();
        let agents = self.agents.clone();
        let controls = move |width: Pixels| {
            let agent = Select::new(&agents).id("picker-agent").small().w(width).appearance(false).disabled(agent_fixed).placeholder("Agent");
            let pickers = pickers
                .iter()
                .map(move |(id, name, state)| Select::new(state).id(SharedString::from(format!("picker-{id}"))).small().w(width).appearance(false).title_prefix(format!("{name}: ")))
                .collect::<Vec<_>>();
            (agent, pickers)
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
        let toolbar = h_flex()
            .relative()
            .gap_2()
            .px_2()
            .pt_1()
            .pb_2()
            .child(measure)
            .child(
                Button::new("attach")
                    .ghost()
                    .rounded(CONTROL_SMALL / 2.)
                    .with_size(CONTROL_SMALL)
                    .icon(IconName::Plus)
                    .accessibility_label("Attach files")
                    .on_click(cx.listener(|this, _, _, cx| this.pick_files(cx))),
            )
            .map(|this| {
                if !narrow {
                    let (agent, pickers) = controls(px(150.));
                    return this.child(agent).children(pickers);
                }
                let trigger = Button::new("options").ghost().rounded(CONTROL_SMALL / 2.).with_size(CONTROL_SMALL).icon(IconName::Settings2).accessibility_label("Agent, model and mode");
                this.child(Popover::new("folded-pickers").anchor(Anchor::BottomLeft).trigger(trigger).content(move |_, _, _| {
                    let (agent, pickers) = controls(px(220.));
                    v_flex().gap_1().child(agent).children(pickers)
                }))
            })
            .child(div().flex_1())
            .children(meter)
            .child(action);
        let form = linear::hairline(v_flex())
            .rounded(px(7.))
            .shadow(linear::card_shadow())
            .border_color(if focused { theme.ring } else { theme.border })
            .hover(|this| this.border_color(theme.input))
            .bg(theme.secondary)
            .when(!self.attachments.is_empty(), |this| this.child(attachments))
            .child(div().px(px(10.)).pt_2().pb_1().text_size(TEXT).child(Textarea::new(&self.input).appearance(false)))
            .child(toolbar);

        v_flex()
            .id("composer")
            .key_context("Composer")
            .w_full()
            .max_w(px(816.))
            .mx_auto()
            .gap_2()
            .px_6()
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
                    this.session.update(cx, |session, cx| session.cancel(cx));
                    cx.stop_propagation();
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
            .child(form)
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

/// The prompt without its model chips: a mention sets the model when picked, so the agent does not need it.
fn without_model_chips(text: &str, chips: &[InlineTokenSpan]) -> String {
    let mut kept = text.to_string();
    for chip in chips.iter().rev().filter(|chip| chip.token().id().starts_with("model:")) {
        kept.replace_range(chip.range(), "");
    }
    kept
}

/// The version in `agent --version` output such as `agent 0.1.121`: its last word, when that starts with a digit.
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

fn on_path(program: &str) -> bool {
    let path = std::env::var_os("PATH").unwrap_or_default();
    std::env::split_paths(&path).any(|dir| dir.join(program).is_file())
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
            let input = cx.new(|cx| gpui_kit::component::input::InputState::new(window, cx));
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
    fn the_installed_version_is_the_last_word_when_it_is_a_number() {
        assert_eq!(installed_version("agent 0.1.121\n").as_deref(), Some("0.1.121"));
        assert_eq!(installed_version("v2.3.0").as_deref(), Some("2.3.0"));
        assert_eq!(installed_version("usage: agent [command]"), None);
        assert!(newer("0.1.122", "0.1.121") && newer("0.10.0", "0.9.9"));
        assert!(!newer("0.1.103", "0.1.121") && !newer("0.1.121", "0.1.121"));
    }

    #[::core::prelude::v1::test]
    fn a_prompt_counts_four_bytes_a_token_and_a_fixed_cost_per_image() {
        assert_eq!(prompt_tokens(&"x".repeat(4000), &["/nowhere/shot.png".to_string(), "/nowhere/missing.txt".to_string()]), 1000 + IMAGE_TOKENS);
    }
}

#[cfg(test)]
mod gui_tests {
    use gpui_kit::test::TestWindowExt as _;
    use gpui_kit::{AnyWindowHandle, AppContext as _, Entity, TestAppContext, px, size};

    use super::Composer;
    use crate::event::{Event, Record};
    use crate::session::Session;
    use crate::store::Store;

    /// A composer `width` wide on a session holding `events`, whose agent command does not exist.
    fn open(cx: &mut TestAppContext, name: &str, width: f32, events: Vec<Event>) -> (AnyWindowHandle, Entity<Composer>, Entity<Session>) {
        cx.update(gpui_kit::init);
        let root = std::env::temp_dir().join(format!("ade-composer-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let store = Store::open(&root).unwrap();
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
    fn a_narrow_composer_folds_its_pickers_into_one_menu(cx: &mut TestAppContext) {
        let (narrow, _, _) = open(cx, "narrow", 480., Vec::new());
        cx.update_window(narrow, |_, window, _| assert!(window.try_find("options").is_some())).unwrap();
        let (wide, _, _) = open(cx, "wide", 900., Vec::new());
        cx.update_window(wide, |_, window, _| assert!(window.try_find("options").is_none())).unwrap();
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

    #[gpui_kit::test]
    fn a_prompt_sent_during_a_turn_goes_when_the_turn_ends(cx: &mut TestAppContext) {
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
            assert!(composer.read(cx).held);
            session.update(cx, |session, cx| session.push(vec![Event::TurnEnd { stop_reason: "end_turn".into(), tokens: None }], cx));
        })
        .unwrap();
        cx.run_until_parked();
        cx.update(|cx| {
            assert!(!composer.read(cx).held);
            assert!(session.read(cx).records.iter().any(|record| matches!(&record.event, Event::User { text, .. } if text == "and then this")));
        });
    }
}
