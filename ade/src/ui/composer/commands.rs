//! What the field does without the agent's turn (`runCommand`, `visit`, `CommandInput` and the dialogs of `composer.tsx`,
//! `windowAction` of `workspace.tsx`): slash commands with their answers, the agent and its options, the background work,
//! and what the conversation asks of the field.

use std::ops::Range;
use std::rc::Rc;
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};

use ade_core::event::ConfigOption;
use ade_host::ipc::{self, SessionAction};
use gpui_kit::base::TextSelection;
use gpui_kit::prelude::*;
use gpui_kit::{App, AsyncWindowContext, Bounds, ClipboardItem, Context, Entity, Focusable, Image, ImageFormat, Keystroke, Pixels, Role, SharedString, Task, WeakEntity, Window, div, px};
use onig::Regex;

use super::attachments::{Attachment, Sized, Source, check, format_size, mime_for};
use super::background::{self, Background, BackgroundEvent};
use super::citations::{self, Quote, comment_place, insert_quote, known_quotes, quote_blocks, quote_markdown, reply_opening};
use super::history::{self, Search, SearchState};
use super::markdown::Edit;
use super::mentions::{Chip, ChipKind};
use super::send::{is_command, requires_confirmation, requires_modifier};
use super::sending::with;
use super::tokens::regex;
use super::view::{Composer, Destination};
use super::{limits, models};
use crate::i18n::tr;
use crate::look::look;
use crate::ui::avif;
use crate::ui::kit::button::{Button, Variant};
use crate::ui::kit::dialog::{self, Dialog, Handle, Header};
use crate::ui::kit::toast_stack::{self, Toast};
use crate::ui::nav::{self, Go, Insert, Page};
use crate::ui::thread::ground::{self, Said, Wish};
use crate::ui::thread::reply::{Panel, Replies};
use crate::ui::thread::shown::Citation;
use crate::ui::thread::{earlier, media, side};
use crate::ui::{data, drafts, environments, files, providers, sessions, settings};
use crate::{host, query};

/// The second Ctrl+C ends the session within this time.
const EXIT: Duration = Duration::from_millis(1500);
/// Percent-encoding of a path's part, as `encodeURIComponent`.
const PART: &percent_encoding::AsciiSet = &percent_encoding::NON_ALPHANUMERIC.remove(b'-').remove(b'_').remove(b'.').remove(b'!').remove(b'~').remove(b'*').remove(b'\'').remove(b'(').remove(b')');

/// `<computer>:<session>` is a session another computer runs, as `/tasks` lists one that was started there.
static ATTACH: LazyLock<Regex> = LazyLock::new(|| regex(r"(?i)\A/(?:attach|resume)\s+(?:([a-z0-9][a-z0-9.-]*):)?([a-z0-9-]+)\z"));
static CLEARED: LazyLock<Regex> = LazyLock::new(|| regex(r"\A/clear confirm \d+\z"));

/// An answer to `/plugins edit` that carries the draft of the setting that was asked for, and of no other.
fn is_plugin_field(command: &str, draft: Option<&str>) -> bool {
    let read = |text: Option<&str>| text.and_then(|text| serde_json::from_str::<Vec<String>>(text).ok());
    let target = read(command.strip_prefix("/plugins edit "));
    let data = read(draft.and_then(|draft| draft.strip_prefix("/plugins set ")));
    target.zip(data).is_some_and(|(target, data)| target.len() == 2 && data.len() == 3 && data[..2] == target[..])
}

/// Opens a file of the message over the window: a picture as one, any other as text.
pub fn show_file(file: &Attachment, window: &mut Window, cx: &mut App) {
    let mime = mime_for(&file.sized.name, &file.sized.kind);
    let format = ImageFormat::from_mime_type(&mime);
    if format.is_none() && mime != avif::MIME {
        let source = file.source.clone();
        return files::attached::open(file.sized.name.clone(), format_size(file.sized.size).into(), move || source.read().ok(), window, cx);
    }
    let (source, name) = (file.source.clone(), SharedString::from(file.sized.name.clone()));
    let read = cx.background_spawn(async move {
        let bytes = source.read().ok()?;
        format.map_or_else(|| avif::image(&bytes), |format| Some(Image::from_bytes(format, bytes.to_vec())))
    });
    window
        .spawn(cx, async move |cx| {
            let Some(image) = read.await else { return };
            let _ = cx.update(|window, cx| media::view(Arc::new(image), name, window, cx));
        })
        .detach();
}

/// The question before a thread goes to OpenAI.
pub struct Feedback {
    composer: WeakEntity<Composer>,
    session: String,
    reason: String,
    posting: bool,
    failure: SharedString,
    dialog: Option<Handle>,
}

impl Feedback {
    fn post(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if std::mem::replace(&mut self.posting, true) {
            return;
        }
        self.failure = SharedString::default();
        cx.notify();
        let (id, reason) = (self.session.clone(), self.reason.clone());
        let sent = host::call(move |app| ipc::codex_upload_feedback(app, id, reason, true), cx);
        cx.spawn_in(window, async move |this, cx| {
            let sent = sent.await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.posting = false;
                match sent {
                    Ok(receipt) => {
                        let _ = this.composer.update(cx, |composer, cx| composer.note(format!("Feedback sent to OpenAI · {receipt}"), cx));
                        this.close(window, cx);
                    }
                    Err(problem) => this.failure = problem.into(),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(dialog) = self.dialog.take() {
            // It draws this view, which is being changed now.
            window.defer(cx, move |window, cx| dialog.close(window, cx));
        }
    }
}

impl Render for Feedback {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let danger = look(cx).danger;
        let send = if self.posting { "Sending…" } else { "Send to OpenAI" };
        let words = (!self.reason.is_empty()).then(|| div().id("reason").max_h(px(192.)).overflow_y_scroll().child(self.reason.clone()));
        let failure = (!self.failure.is_empty()).then(|| div().id("failure").role(Role::Alert).text_color(danger).child(self.failure.clone()));
        let cancel = Button::new("cancel").variant(Variant::Secondary).label(tr("Cancel", cx)).disabled(self.posting).on_click(cx.listener(|this, _, window, cx| this.close(window, cx)));
        let send = Button::new("send").label(tr(send, cx)).disabled(self.posting).on_click(cx.listener(|this, _, window, cx| this.post(window, cx)));
        div().children(words).children(failure).child(div().flex().justify_end().gap(px(8.)).child(cancel).child(send))
    }
}

/// The dialog of what the commands of `id` answer. A choice in it runs as another command.
pub(super) fn replies(id: &str, cx: &mut Context<Composer>) -> Entity<Replies> {
    let (runs, closes) = (cx.weak_entity(), cx.weak_entity());
    let run = Rc::new(move |command: String, window: &mut Window, cx: &mut App| {
        // The second click of a double one comes before the dialog shows that it waits.
        let _ = runs.update(cx, |this, cx| {
            if !this.handling {
                this.run(command, window, cx)
            }
        });
    });
    let close = Rc::new(move |window: &mut Window, cx: &mut App| drop(closes.update(cx, |this, cx| this.close_panel(window, cx))));
    let id = id.to_string();
    cx.new(|cx| Replies::new(id, run, close, cx))
}

impl Composer {
    // --- Commands ----------------------------------------------------------------------------------------------------

    /// The server can finish a choice after its dialog has closed. Only the latest command may change this composer,
    /// with its error and that it waits.
    fn start_command(&mut self, cx: &mut Context<Self>) -> u64 {
        self.revision += 1;
        self.waiting = true;
        self.problem = SharedString::default();
        cx.notify();
        self.revision
    }

    /// Runs a command at once and reports why it failed.
    pub(super) fn run(&mut self, command: String, window: &mut Window, cx: &mut Context<Self>) {
        self.run_or(command, |_, _, _| {}, window, cx);
    }

    fn run_or(&mut self, command: String, failed: impl FnOnce(&mut Composer, &mut Window, &mut Context<Composer>) + 'static, window: &mut Window, cx: &mut Context<Self>) {
        self.handling = true;
        cx.spawn_in(window, async move |this, cx| {
            let done = run_command(&this, command, cx).await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.handling = false;
                if let Err(problem) = done {
                    failed(this, window, cx);
                    this.report(problem, cx);
                }
            });
        })
        .detach();
    }

    /// A key of the CLI that changes a mode and says the new one, without an answer on screen.
    pub(super) fn cycle(&mut self, command: String, cx: &mut Context<Self>) {
        self.tell(SessionAction::Command, command, cx);
    }

    /// What the session answers stands over the field, a refusal too: it is news, not a problem.
    pub(super) fn send_to_background(&mut self, cx: &mut Context<Self>) {
        self.problem = SharedString::default();
        let id = self.id.clone();
        let told = host::call(move |app| ipc::session_action(app, id, SessionAction::Background, String::new()), cx);
        cx.spawn(async move |this, cx| {
            let words = told.await.map_or_else(|problem| problem.to_string(), |reply| reply.text);
            let _ = this.update(cx, |this, cx| this.note(words, cx));
        })
        .detach();
    }

    fn tell(&mut self, action: SessionAction, text: String, cx: &mut Context<Self>) {
        let id = self.id.clone();
        let told = host::call(move |app| ipc::session_action(app, id, action, text), cx);
        cx.spawn(async move |this, cx| {
            let told = told.await;
            let _ = this.update(cx, |this, cx| match told {
                Ok(reply) if !reply.text.is_empty() => this.announce(reply.text, cx),
                Ok(_) => {}
                Err(problem) => this.report(problem, cx),
            });
        })
        .detach();
    }

    /// Shows the answer of a command in the one dialog for them, or closes it.
    fn show_panel(&mut self, panel: Option<Panel>, window: &mut Window, cx: &mut Context<Self>) {
        self.panel = panel.is_some();
        cx.notify();
        self.replies.update(cx, |replies, cx| replies.show(panel, window, cx));
    }

    fn close_panel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.revision += 1;
        self.waiting = false;
        self.problem = SharedString::default();
        self.show_panel(None, window, cx);
        self.changed(window, cx);
    }

    /// The commands that are the window's. None leaves it to the session.
    fn window_action(&mut self, command: &str, window: &mut Window, cx: &mut Context<Self>) -> Result<Option<Task<Result<(), String>>>, String> {
        let info = self.facts.info.clone();
        let project = self.facts.project();
        if let Some(place) = command.strip_prefix("/env ").map(str::trim).filter(|place| !place.is_empty() && !place.contains(char::is_whitespace)) {
            let (place, of) = (place.to_string(), project.clone());
            let launch = if place == "auto" {
                host::call(move |app| async move { ade_host::environments::environment_place(app.state(), of).await.map(|placed| placed.command) }, cx)
            } else {
                host::call(move |app| environments::data::launch(app, place), cx)
            };
            return Ok(Some(cx.spawn_in(window, async move |_, cx| {
                let command = launch.await?;
                let _ = cx.update(|window, cx| nav::go(Go::New { project: Some(project), command: Some(command) }, window, cx));
                Ok(())
            })));
        }
        match command {
            "/resume" => sessions::choose(sessions::Saved::Resume, Some(self.id.clone()), window, cx),
            "/attach" => sessions::choose(sessions::Saved::Attach, Some(self.id.clone()), window, cx),
            "/env" => {
                let current = info.and_then(|info| info.remote_host).filter(|host| !host.is_empty()).unwrap_or_else(|| "local".into());
                environments::pick(project, None, Some(current), window, cx);
            }
            "/move" if info.is_some() => environments::hand_off(self.id.clone(), window, cx),
            "/stats" => nav::go(Go::Page(Page::Usage), window, cx),
            "/voice settings" => nav::go(Go::Page(Page::Settings(Some("Voice".into()))), window, cx),
            "/login" | "/logout" | "/usagefleet" => {
                let here = info.is_some_and(|info| info.remote_host.is_none_or(|host| host.is_empty()) && info.transfer.is_none() && !info.command.iter().any(|argument| argument == "--on"));
                if !here {
                    return Err("Manage accounts on the trusted session host.".into());
                }
                let what = match command {
                    "/login" => providers::Account::Login,
                    "/logout" => providers::Account::Logout,
                    _ => providers::Account::UsageFleet,
                };
                if what == providers::Account::Logout {
                    nav::go(Go::Page(Page::Settings(Some("Providers".into()))), window, cx);
                }
                providers::account(what, self.id.clone(), window, cx);
            }
            "/quit" | "/exit" => {
                let saving = drafts::flush(cx);
                return Ok(Some(cx.spawn(async move |_, cx| {
                    saving.await?;
                    cx.update(host::quit);
                    Ok(())
                })));
            }
            _ => return Ok(None),
        }
        Ok(Some(Task::ready(Ok(()))))
    }

    /// The window shows `next`, which a command of this session opened; `fresh` keeps the earlier conversation above it.
    pub(super) fn open_session(&mut self, next: String, fresh: bool, window: &mut Window, cx: &mut Context<Self>) {
        // A session that leaves no trace leaves none in the next one either.
        if fresh && !self.facts.untraced() {
            let conversation = self.conversation.clone();
            let rows = conversation.read(cx).rows().to_vec();
            earlier::remember(&self.id, &next, &rows, cx);
        }
        let to = if self.lane { Go::Lane { session: next, replace: Some(self.id.clone()) } } else { Go::Session(next) };
        nav::go(to, window, cx);
    }

    /// Another try at a session that a command opened and the window could not show.
    pub(super) fn visit_again(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(to) = self.destination.clone() else { return };
        let revision = self.start_command(cx);
        cx.spawn_in(window, async move |this, cx| {
            visit(&this, to, revision, cx).await;
            finish(&this, revision, cx);
        })
        .detach();
    }

    // --- Keys --------------------------------------------------------------------------------------------------------

    /// The CLI's keys for commands and for leaving. A slash command is a private control, even while the model answers:
    /// it is neither queued as a prompt nor sent to the model as steering.
    pub(super) fn command_key(&mut self, stroke: &Keystroke, repeated: bool, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.locked(cx) {
            return false;
        }
        let held = stroke.modifiers;
        let control = held.control && held.number_of_modifiers() == 1;
        let (value, selection) = self.field.read(cx).text(cx);
        if control && matches!(stroke.key.as_str(), "c" | "d") {
            return self.leave_key(stroke.key == "c", value.is_empty(), selection.is_empty(), repeated, window, cx);
        }
        if self.exit_until.take().is_some() {
            cx.notify();
        }
        let blocked = self.handling || self.waiting;
        let search = SearchState { offered: self.facts.has("history"), occupied: self.busy(cx), waits: self.facts.waits("/history"), blocked };
        if let Some(search) = history::search(stroke, repeated, search) {
            // A search is a control: only what is picked in it can replace a draft.
            match search {
                Search::Run => self.run("/history".into(), window, cx),
                Search::Wait => self.wait_for_turn("/history", cx),
                Search::Swallow => {}
            }
            return true;
        }
        if stroke.key != "enter" || repeated || held.shift || held.alt || (!held.platform && !held.control && requires_modifier(self.shortcut(cx), &value)) {
            return false;
        }
        let direct = matches!(value.trim(), "/detach" | "/voice");
        if self.menu.read(cx).is_open() && !value.contains(' ') && !direct {
            return false;
        }
        self.direct_command(&value, window, cx)
    }

    /// Ctrl+C empties the field, and ends the session when it is pressed twice in an empty one; Ctrl+D ends it at once.
    fn leave_key(&mut self, copies: bool, empty: bool, unselected: bool, repeated: bool, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let armed = self.exit_until.take().is_some_and(|until| Instant::now() < until);
        cx.notify();
        if copies && (!unselected || TextSelection::has_selection(window, cx)) {
            return false;
        }
        if repeated {
            return true;
        }
        if !empty {
            if copies {
                self.field.update(cx, |field, cx| field.set("", window, cx));
            }
            return true;
        }
        if !self.files.read(cx).list.is_empty() || self.handling || self.waiting || self.sending {
            return true;
        }
        if !self.queue.read(cx).entries.is_empty() {
            self.report("Send or remove queued messages before closing the session.", cx);
        } else if copies && !armed {
            self.exit_until = Some(Instant::now() + EXIT);
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(EXIT).await;
                let _ = this.update(cx, |_, cx| cx.notify());
            })
            .detach();
        } else {
            self.ground.update(cx, |_, cx| cx.emit(Said::Leave { stop: true }));
        }
        true
    }

    /// Runs a command that need not wait for the running turn; false leaves the text to the form.
    pub(super) fn direct_command(&mut self, value: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let leaves = value.trim() == "/detach";
        let direct = leaves || value.trim() == "/voice";
        if !is_command(value) || !self.files.read(cx).list.is_empty() || (!self.facts.working && !direct) || self.facts.waits(value) {
            return false;
        }
        if self.handling || self.waiting {
            return true;
        }
        if leaves && !self.queue.read(cx).entries.is_empty() {
            self.report("There are messages still queued in this window. Send or remove them before detaching.", cx);
            return true;
        }
        self.field.update(cx, |field, cx| field.set("", window, cx));
        let typed = value.to_string();
        let back = typed.clone();
        let failed = move |this: &mut Composer, window: &mut Window, cx: &mut Context<Composer>| {
            if this.field.read(cx).value(cx).is_empty() {
                this.field.update(cx, |field, cx| field.set(back, window, cx));
            }
        };
        self.run_or(typed, failed, window, cx);
        true
    }

    // --- The agent and its options -----------------------------------------------------------------------------------

    pub(super) fn pick_agent(&mut self, picked: String, _: &mut Window, cx: &mut Context<Self>) {
        let agent = self.facts.agent.clone();
        let choice = models::harness_choices(&self.agents(cx), &agent).into_iter().find(|choice| choice.command.join(" ") == picked);
        let Some(choice) = choice.filter(|_| picked != agent.join(" ")) else { return };
        self.problem = SharedString::default();
        cx.notify();
        let (id, saving) = (self.id.clone(), drafts::flush(cx));
        let switched = cx.spawn(async move |_, cx| {
            saving.await?;
            cx.update(|cx| host::blocking(move |app| ipc::switch_agent(app, id, choice.command), cx)).await
        });
        let started = self.reload_after(switched, cx);
        self.report_failure(started, cx);
    }

    fn report_failure(&mut self, done: Task<Result<(), String>>, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            if let Err(problem) = done.await {
                let _ = this.update(cx, |this, cx| this.report(problem, cx));
            }
        })
        .detach();
    }

    pub(super) fn pick_option(&mut self, option: ConfigOption, value: String, window: &mut Window, cx: &mut Context<Self>) {
        if !requires_confirmation(&option.category, &value) {
            return self.set_option(option, value, false, None, window, cx);
        }
        let (allowed, closed) = (cx.weak_entity(), cx.weak_entity());
        let dialog = Dialog::new(move |dialog, _, cx| {
            let (cancel, allow, allowed) = (dialog.clone(), dialog.clone(), allowed.clone());
            let cancel = Button::new("cancel").variant(Variant::Secondary).label(tr("Cancel", cx)).on_click(move |_, window, cx| cancel.close(window, cx));
            let allow = Button::new("allow").label(tr("Allow full access", cx)).on_click(move |_, window, cx| {
                let _ = allowed.update(cx, |this, cx| {
                    if let Some((option, value, _)) = this.dangerous.take() {
                        this.set_option(option, value, true, None, window, cx);
                    }
                });
                allow.close(window, cx);
            });
            let head = Header::new(dialog).title(tr("Allow full access?", cx)).description(tr("The agent may change files and run commands without asking you first.", cx));
            div().child(head).child(dialog::body().child(div().flex().justify_end().gap(px(8.)).child(cancel).child(allow)))
        })
        .name(tr("Allow full access?", cx))
        .on_close(move |_, cx| drop(closed.update(cx, |this, _| this.dangerous = None)))
        .open(window, cx);
        self.dangerous = Some((option, value, dialog));
    }

    /// The question before full access is about the mode the user saw: a mode that changed meanwhile ends it.
    pub(super) fn follow_dangerous(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((asked, value, _)) = &self.dangerous else { return };
        let same =
            self.facts.config.iter().find(|option| option.id == asked.id).is_some_and(|now| {
                now.category == asked.category && now.current == asked.current && now.mode_revision == asked.mode_revision && now.choices.iter().any(|choice| choice.value == *value)
            });
        if let Some((_, _, dialog)) = self.dangerous.take_if(|_| !same) {
            window.defer(cx, move |window, cx| dialog.close(window, cx));
            self.report("The permission mode changed. Review it again before allowing full access.", cx);
        }
    }

    /// `says`: what a toast says once the agent has it.
    fn set_option(&mut self, option: ConfigOption, value: String, confirmed: bool, says: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        self.problem = SharedString::default();
        cx.notify();
        let id = self.id.clone();
        let set = host::call(move |app| ipc::set_option(app, id, option, value, Some(confirmed)), cx);
        cx.spawn_in(window, async move |this, cx| {
            let set = set.await;
            let _ = this.update_in(cx, |this, window, cx| match (set, says) {
                (Err(problem), _) => this.report(problem, cx),
                (Ok(()), Some(words)) => drop(toast_stack::show(Toast::info(words).id("effort"), window, cx)),
                _ => {}
            });
        })
        .detach();
    }

    /// The agent's effort: a step up or down, or its picker.
    fn effort(&mut self, up: Option<bool>, window: &mut Window, cx: &mut Context<Self>) {
        let state = &self.facts.state;
        let rests = self.facts.asks || self.queue.read(cx).editing.is_some() || self.waiting || self.panel || state.offline || state.preparing.is_some() || self.locked(cx);
        let Some(option) = models::effort_of(&self.facts.config).filter(|_| !rests).cloned() else { return };
        let Some(up) = up else {
            return self.pickers.update(cx, |pickers, cx| pickers.toggle_effort(cx));
        };
        if let Some(next) = models::step(&option.choices, &option.current, up) {
            let says = format!("{}: {}", option.name, models::label(&next));
            self.set_option(option, next.value, false, Some(says), window, cx);
        }
    }

    // --- Dialogs and rows --------------------------------------------------------------------------------------------

    pub(super) fn ask_feedback(&mut self, reason: &str, window: &mut Window, cx: &mut Context<Self>) {
        let (composer, closed) = (cx.weak_entity(), cx.weak_entity());
        let feedback = cx.new(|_| Feedback { composer, session: self.id.clone(), reason: reason.into(), posting: false, failure: SharedString::default(), dialog: None });
        let (shown, asked) = (feedback.clone(), feedback.clone());
        let dialog = Dialog::new(move |dialog, _, cx| {
            let about = "Codex will upload this conversation, Codex logs and your description to OpenAI. They may include private data.";
            div().child(Header::new(dialog).title(tr("Send feedback to OpenAI?", cx)).description(tr(about, cx))).child(dialog::body().child(shown.clone()))
        })
        .name(tr("Send feedback to OpenAI?", cx))
        // What is on its way cannot be taken back: its outcome shows here.
        .on_ask(move |_, _, cx| !asked.read(cx).posting)
        .on_close(move |_, cx| drop(closed.update(cx, |this, _| this.feedback = None)))
        .open(window, cx);
        feedback.update(cx, |feedback, _| feedback.dialog = Some(dialog));
        self.feedback = Some(feedback);
    }

    /// Down in an empty field: what runs behind the session, to look at or stop.
    pub(super) fn show_background(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let state = &self.facts.state;
        if !state.served || self.waiting || self.panel || state.offline || state.preparing.is_some() || self.background.is_some() {
            return;
        }
        let (revision, reading) = (self.revision, background::read(&self.id, cx));
        cx.spawn_in(window, async move |this, cx| {
            let rows = reading.await;
            let _ = this.update_in(cx, |this, window, cx| {
                // It never takes the focus from what the user went on to do.
                let still = this.revision == revision && this.field.focus_handle(cx).is_focused(window) && this.field.read(cx).value(cx).is_empty() && this.files.read(cx).list.is_empty();
                match rows {
                    Err(problem) if this.revision == revision => this.report(problem, cx),
                    Ok(rows) if still && !rows.is_empty() => {
                        let shown = cx.new(|cx| Background::new(rows, window, cx));
                        let heard = cx.subscribe_in(&shown, window, |this, _, event, window, cx| this.background_said(event, window, cx));
                        this.background = Some((shown, heard));
                        cx.notify();
                    }
                    _ => {}
                }
            });
        })
        .detach();
    }

    fn background_said(&mut self, event: &BackgroundEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.background = None;
        if !matches!(event, BackgroundEvent::Closed { restore: false }) {
            self.focus_field(window, cx);
        }
        match event {
            BackgroundEvent::Closed { .. } => {}
            BackgroundEvent::Open(panel) => self.show_panel(Some(panel.clone()), window, cx),
            BackgroundEvent::Stop(command) => self.run(command.clone(), window, cx),
        }
        cx.notify();
    }

    /// Draws on a picture of the message; several ask which first.
    pub(super) fn annotate(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mut pictures = super::files::pictures(&self.files.read(cx).list);
        if pictures.len() < 2 {
            if let Some(only) = pictures.pop() {
                self.draw_on(only, window, cx);
            }
            return;
        }
        let this = cx.weak_entity();
        Dialog::new(move |dialog, _, cx| {
            let rows = pictures.iter().map(|picture| {
                let (this, picture, close) = (this.clone(), picture.clone(), dialog.clone());
                Button::new(("picture", picture.id)).variant(Variant::Ghost).label(picture.sized.name.clone()).on_click(move |_, window, cx| {
                    close.close(window, cx);
                    let _ = this.update(cx, |this, cx| this.draw_on(picture.clone(), window, cx));
                })
            });
            let rows = div().id("pictures").flex().flex_col().items_start().max_h(px(320.)).overflow_y_scroll().children(rows);
            div().child(Header::new(dialog).title(tr("Annotate an image", cx)).description(tr("Choose the picture to draw on.", cx))).child(dialog::body().child(rows))
        })
        .name(tr("Annotate an image", cx))
        .fades()
        .open(window, cx);
    }

    fn draw_on(&mut self, picture: Attachment, window: &mut Window, cx: &mut Context<Self>) {
        let (this, id, source) = (cx.weak_entity(), picture.id, picture.source);
        let done = move |name: String, bytes: Vec<u8>, _: &mut Window, cx: &mut App| {
            let marked = (Sized { name, size: bytes.len() as u64, kind: "image/png".into() }, Source::Bytes(bytes.into()));
            let _ = this.update(cx, |this, cx| {
                // The marked copy takes the original's place in the message, if it still fits there.
                let others: Vec<Sized> = this.files.read(cx).list.iter().filter(|file| file.id != id).map(|file| file.sized.clone()).collect();
                match check(&marked.0, &others, true) {
                    Some(refused) => this.say_folder(&refused, cx),
                    None => this.files.update(cx, |files, cx| {
                        files.remove(id, cx);
                        files.add(vec![marked], cx);
                    }),
                }
            });
        };
        let read = cx.background_spawn(async move { source.read() });
        cx.spawn_in(window, async move |this, cx| match read.await {
            Ok(bytes) => drop(cx.update(|window, cx| crate::ui::files::annotate(picture.sized.name, bytes.to_vec(), done, window, cx))),
            Err(error) => drop(this.update(cx, |this, cx| this.report(error.to_string(), cx))),
        })
        .detach();
    }

    // --- What the conversation asks ----------------------------------------------------------------------------------

    pub(super) fn wish(&mut self, wish: Wish, window: &mut Window, cx: &mut Context<Self>) {
        match wish {
            Wish::Cite(citation, at) => self.cite(citation, Some(at), window, cx),
            Wish::Reply(citation) => self.cite(citation, None, window, cx),
            Wish::Retry(retry) => self.retry_prompt(retry.prompt, retry.nth, retry.attachments, window, cx),
            Wish::Focus => self.focus_field(window, cx),
            Wish::Command(command) => match command.as_ref() {
                "ade::PickEffort" => self.effort(None, window, cx),
                "ade::IncreaseEffort" => self.effort(Some(true), window, cx),
                "ade::DecreaseEffort" => self.effort(Some(false), window, cx),
                "ade::PickModel" => self.pickers.update(cx, |pickers, cx| pickers.toggle_models(window, cx)),
                other => self.pickers.update(cx, |pickers, cx| pickers.command(other, window, cx)),
            },
            // The message on its way to a new session stays as it is.
            _ if self.locked(cx) => {}
            Wish::Edit(prompt) => {
                self.field.update(cx, |field, cx| field.set(prompt, window, cx));
                self.focus_field(window, cx);
            }
            Wish::Append(words) => {
                let value = self.field.read(cx).value(cx);
                let before = value.trim_end();
                let next = if before.is_empty() { format!("{words}\n\n") } else { format!("{before}\n\n{words}\n\n") };
                self.write(Edit::at(next.clone(), next.len()), window, cx);
            }
            Wish::Insert(Insert::File(path)) => {
                let (value, selection) = self.field.read(cx).text(cx);
                let at = if self.used() { selection } else { value.len()..value.len() };
                // The path goes in as it is, spaces included: the agent reads the mention up to the space after it.
                let words = format!("{}@{path} ", space_after(&value[..at.start]));
                self.field.update(cx, |field, cx| field.insert(&words, at, window, cx));
            }
            Wish::Insert(Insert::Session(link)) => {
                let value = self.field.read(cx).value(cx);
                let next = side::with_mention(&value, &link);
                if next != *value {
                    let end = next.len();
                    self.write(Edit::at(next, end), window, cx);
                }
                self.focus_field(window, cx);
            }
            Wish::Insert(Insert::Text(markdown)) => {
                let value = self.field.read(cx).value(cx);
                self.write(insert_quote(&value, value.len(), &markdown, false), window, cx);
                self.focus_field(window, cx);
            }
        }
    }

    pub(super) fn write(&mut self, edit: Edit, window: &mut Window, cx: &mut Context<Self>) {
        self.field.update(cx, |field, cx| field.apply(edit, window, cx));
    }

    /// Quotes a reply in the draft: a citation, whose text is at `at` in the window, where the caret is; a reply's quote
    /// before the draft, one at a time.
    fn cite(&mut self, citation: Citation, at: Option<Bounds<Pixels>>, window: &mut Window, cx: &mut Context<Self>) {
        if self.locked(cx) {
            return;
        }
        // Only "Reply to this response" hands over more than a selection may hold: it is answered by how it starts.
        let reply = at.is_none() || limits::units(&citation.text) > citations::MAX_CHARS;
        let markdown = if reply { quote_markdown(&reply_opening(&citation.text)) } else { citation.markdown };
        if markdown.chars().all(|letter| letter == '>' || letter.is_whitespace()) {
            return;
        }
        let source = citations::Source { session: citation.session, row: citation.row, turns: citation.turns as u64, reply };
        citations::remember(&markdown, source, !self.facts.untraced(), cx);
        (self.problem, self.notice) = Default::default();
        let (value, selection) = self.field.read(cx).text(cx);
        let same = quote_blocks(&value).into_iter().find(|block| value[block.clone()] == markdown);
        let fresh = same.is_none();
        let edit = if let Some(same) = same {
            // Quoted already: the caret goes to what is typed about it.
            let place = comment_place(&value, same.end);
            let caret = if reply { place.text.len() } else { place.end };
            Edit::at(place.text, caret)
        } else if reply {
            // One response is replied to at a time: the quote of an earlier reply gives way.
            let earlier = known_quotes(&value, cx).into_iter().find(|quote| quote.source.reply);
            let draft = earlier.map_or_else(|| value.to_string(), |quote| citations::remove_quote(&value, &quote.range).text);
            insert_quote(&draft, 0, &markdown, true)
        } else {
            let caret = if self.used() { selection.end } else { value.len() };
            insert_quote(&value, caret, &markdown, false)
        };
        self.write(edit, window, cx);
        self.focus_field(window, cx);
        let value = self.field.read(cx).value(cx);
        let quote = quote_blocks(&value).into_iter().find(|block| value[block.clone()] == markdown);
        let Some((quote, at)) = quote.zip(at.filter(|_| !reply)) else {
            return self.ground.update(cx, |_, cx| cx.emit(Said::Cited));
        };
        self.open_comment(&quote, fresh, at, window, cx);
        self.ground.update(cx, |_, cx| cx.emit(Said::Citing));
    }

    /// Writes a saved key where the caret is, on a line of its own.
    pub(super) fn insert_key(&mut self, words: &str, window: &mut Window, cx: &mut Context<Self>) {
        let (value, selection) = self.field.read(cx).text(cx);
        let line = if space_after(&value[..selection.start]).is_empty() { "" } else { "\n" };
        self.field.update(cx, |field, cx| field.insert(&format!("{line}{words}"), selection, window, cx));
        self.focus_field(window, cx);
    }

    /// A quote's chip leads back: to its row in this thread, or to the session it was taken from.
    pub(super) fn open_quote(&mut self, quote: &Quote, window: &mut Window, cx: &mut Context<Self>) {
        self.notice = SharedString::default();
        cx.notify();
        let (session, row) = (quote.source.session.clone(), quote.source.row);
        if session != self.id {
            nav::go(Go::Session(session), window, cx);
        } else if self.conversation.read(cx).rows().iter().any(|shown| shown.id == row) {
            self.ground.update(cx, |_, cx| cx.emit(Said::Reveal(row)));
        } else {
            self.note("The quoted response is no longer shown in this thread.", cx);
        }
    }

    /// The comment on a quote is what is typed under it: the pencil of its chip, which is at `at`, opens it.
    pub(super) fn comment_quote(&mut self, quote: &Quote, at: Bounds<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let value = self.field.read(cx).value(cx);
        if quote_blocks(&value).contains(&quote.range) {
            self.open_comment(&quote.range, false, at, window, cx);
        }
    }

    pub(super) fn remove_quote(&mut self, range: &Range<usize>, window: &mut Window, cx: &mut Context<Self>) {
        let value = self.field.read(cx).value(cx);
        // A draft that changed since the chip was drawn has no quote there.
        if quote_blocks(&value).contains(range) {
            self.write(citations::remove_quote(&value, range), window, cx);
        }
    }

    pub(super) fn open_mention(&mut self, chip: &Chip, window: &mut Window, cx: &mut Context<Self>) {
        let value = chip.value.clone();
        match chip.kind {
            ChipKind::Thread => nav::go(Go::Session(value), window, cx),
            ChipKind::Project => nav::go(Go::Project(value), window, cx),
            ChipKind::Model => self.pickers.update(cx, |pickers, cx| pickers.toggle_models(window, cx)),
            ChipKind::Environment => nav::go(Go::Page(Page::Settings(Some("Environments".into()))), window, cx),
            ChipKind::File => self.open_file_mention(value, cx),
            ChipKind::PullRequest | ChipKind::Skill => {}
        }
    }

    fn open_file_mention(&mut self, path: String, cx: &mut Context<Self>) {
        let url = path.split('/').map(|part| percent_encoding::utf8_percent_encode(part, PART).to_string()).collect::<Vec<_>>().join("/");
        let open = |this: &mut Composer, url: String, cx: &mut Context<Composer>| this.ground.update(cx, |_, cx| cx.emit(Said::Open { url, modified: false }));
        // The files of another computer are not listed here.
        if self.facts.remote() {
            return open(self, url, cx);
        }
        let id = self.id.clone();
        let files = host::call(move |app| async move { ade_host::thread::session_files(app.state(), id).await }, cx);
        cx.spawn(async move |this, cx| {
            let there = files.await.is_ok_and(|files| files.contains(&path));
            let _ = this.update(cx, |this, cx| if there { open(this, url, cx) } else { this.note(format!("File unavailable: {path}"), cx) });
        })
        .detach();
    }

    /// Starts the session again, as the menu of its row asks.
    pub(super) fn restart(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.waiting || self.busy(cx) || self.panel || self.fresh.read(cx).pending() {
            return self.report("Wait for the current command to finish before restarting.", cx);
        }
        if !self.queue.read(cx).entries.is_empty() {
            return self.report("Wait for queued messages to run or remove them before restarting.", cx);
        }
        if self.facts.state.served {
            return self.run("/reload".into(), window, cx);
        }
        let (id, saving) = (self.id.clone(), drafts::flush(cx));
        let restarted = cx.spawn(async move |_, cx| {
            saving.await?;
            cx.update(|cx| host::blocking(move |app| ipc::restart_provider(app, id, None, None), cx)).await
        });
        let started = self.reload_after(restarted, cx);
        self.report_failure(started, cx);
    }
}

/// A space when the text before does not end with one.
fn space_after(before: &str) -> &'static str {
    if before.is_empty() || before.ends_with(char::is_whitespace) { "" } else { " " }
}

/// Runs a command of the field, of an answer or of the queue. Only the latest one's error is anyone's.
pub(super) async fn run_command(this: &WeakEntity<Composer>, command: String, cx: &mut AsyncWindowContext) -> Result<(), String> {
    let revision = with(this, cx, |this, _, cx| this.start_command(cx))?;
    let done = perform(this, &command, revision, cx).await;
    if finish(this, revision, cx) { done } else { Ok(()) }
}

/// Whether the command was still the latest; then nothing waits any more.
fn finish(this: &WeakEntity<Composer>, revision: u64, cx: &mut AsyncWindowContext) -> bool {
    let ended = this.update_in(cx, |this, window, cx| {
        let latest = this.revision == revision;
        if latest {
            this.waiting = false;
            this.changed(window, cx);
        }
        latest
    });
    ended.unwrap_or(false)
}

fn is_latest(this: &WeakEntity<Composer>, revision: u64, cx: &AsyncWindowContext) -> bool {
    this.read_with(cx, |this, _| this.revision == revision).unwrap_or(false)
}

async fn perform(this: &WeakEntity<Composer>, command: &str, revision: u64, cx: &mut AsyncWindowContext) -> Result<(), String> {
    let requested = command.trim();
    let taken = with(this, cx, |this, window, cx| -> Result<Option<Task<Result<(), String>>>, String> {
        if this.side.update(cx, |side, cx| side.handle(command, window, cx)) {
            return Ok(Some(Task::ready(Ok(()))));
        }
        if requested == "/voice" {
            let started = this.dictation.update(cx, |dictation, cx| dictation.start(cx));
            return Ok(Some(cx.background_spawn(async move { started.await.map_err(|refused| refused.message) })));
        }
        if let Some(acted) = ground::act(&this.ground.clone(), requested, Vec::new(), window, cx) {
            return Ok(Some(acted));
        }
        this.window_action(requested, window, cx)
    })??;
    if let Some(taken) = taken {
        taken.await?;
        if is_latest(this, revision, cx) {
            let _ = this.update_in(cx, |this, window, cx| this.show_panel(None, window, cx));
        }
        return Ok(());
    }
    if let Some(to) = ATTACH.captures(requested) {
        let here = with(this, cx, |this, _, _| data::environment_of(&this.facts.agent).map(str::to_string))?;
        let to = Destination { host: to.at(1).map(str::to_string).or(here), session: to.at(2).unwrap_or_default().into(), fresh: false };
        visit(this, to, revision, cx).await;
        return Ok(());
    }

    let (id, asked) = (with(this, cx, |this, _, _| this.id.clone())?, command.to_string());
    let running = cx.update(|_, cx| host::call(move |app| ipc::session_action(app, id, SessionAction::Command, asked), cx)).map_err(|problem| problem.to_string())?;
    let mut reply = running.await?;
    if !is_latest(this, revision, cx) {
        return Ok(());
    }
    if let Some(session) = reply.session.clone().filter(|_| reply.document.is_none()) {
        with(this, cx, |this, _, cx| this.answered(requested, &reply, cx))?;
        visit(this, Destination { host: reply.host.clone(), session, fresh: CLEARED.find(requested).is_some() }, revision, cx).await;
        return Ok(());
    }
    with(this, cx, |this, window, cx| {
        let first = !this.panel;
        if first && this.fresh.update(cx, |fresh, cx| fresh.arm(command, &reply, cx)) {
            return Ok(());
        }
        this.answered(requested, &reply, cx);
        if let Some(document) = reply.document.take() {
            settings::memory::open(this.id.clone(), document, window, cx)?;
            this.show_panel(None, window, cx);
            return Ok(());
        }
        // Only a command that was typed here may change the clipboard: never one another answer offered as a choice.
        let copies = first && matches!(requested, "/copy" | "/copy-session-path") && reply.panel.is_none() && !reply.started && reply.draft.is_none() && reply.choices.is_empty();
        let copied = reply.copy.clone().filter(|_| copies);
        if let Some(copied) = &copied {
            cx.write_to_clipboard(ClipboardItem::new_string(copied.clone()));
        }
        let field = reply.panel.is_none() && is_plugin_field(requested, reply.draft.as_deref());
        let shows = copied.is_some() || field || (!reply.started && reply.draft.is_none());
        if let Some(draft) = reply.draft.clone().filter(|_| !field) {
            this.field.update(cx, |field, cx| field.set(draft, window, cx));
            this.focus_field(window, cx);
        }
        let panel = shows.then(|| Panel { copied: copied.is_some(), ..Panel::new(command, Rc::new(reply)) });
        this.show_panel(panel, window, cx);
        Ok(())
    })?
}

impl Composer {
    /// What an answer changes elsewhere. History, credentials, plugin panels and what goes to the clipboard never reach
    /// the conversation.
    fn answered(&mut self, command: &str, reply: &ipc::SessionReply, cx: &mut Context<Self>) {
        if matches!(command, "/help" | "/hotkeys") && !reply.text.is_empty() && reply.panel.is_none() {
            let said = Said::Answer { command: command.to_string().into(), text: reply.text.clone().into() };
            self.ground.update(cx, |_, cx| cx.emit(said));
        }
        if command.strip_prefix("/goal").is_some_and(|rest| rest.starts_with(char::is_whitespace)) {
            query::invalidate(&format!("thread-goal/{}", self.id), cx);
        }
        if command.starts_with("/tasks stop ") {
            query::invalidate(data::SIDEBAR, cx);
        }
    }
}

/// Opens a session of the command line and shows it. A failure keeps its name for another try, since a second
/// confirmation could make a second fork.
async fn visit(this: &WeakEntity<Composer>, to: Destination, revision: u64, cx: &mut AsyncWindowContext) {
    let opened = open(this, &to, revision, cx).await;
    if !is_latest(this, revision, cx) {
        return;
    }
    let _ = this.update_in(cx, |this, window, cx| {
        this.show_panel(None, window, cx);
        match opened {
            Ok(next) => {
                this.destination = None;
                this.open_session(next, to.fresh, window, cx);
            }
            Err(problem) => {
                this.destination = Some(to);
                this.report(problem, cx);
            }
        }
    });
}

async fn open(this: &WeakEntity<Composer>, to: &Destination, revision: u64, cx: &mut AsyncWindowContext) -> Result<String, String> {
    let (from, saving) = with(this, cx, |this, _, cx| (to.fresh.then(|| this.id.clone()), drafts::flush(cx)))?;
    saving.await?;
    if !is_latest(this, revision, cx) {
        return Err(String::new());
    }
    let (host, session) = (to.host.clone().filter(|host| host != "local"), to.session.clone());
    let opening = cx.update(|_, cx| host::call(move |app| async move { ade_host::cli_sessions::open_cli_session(app.state(), app.state(), host, session, from).await }, cx));
    let next = opening.map_err(|problem| problem.to_string())?.await?;
    let _ = cx.update(|_, cx| [data::SIDEBAR, data::SESSIONS, data::ACTIVITY, "cli-sessions"].map(|key| query::invalidate(key, cx)));
    Ok(next)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_plugin_setting_is_the_one_that_was_asked_for() {
        let edit = r#"/plugins edit ["mail","from"]"#;
        assert!(is_plugin_field(edit, Some(r#"/plugins set ["mail","from","me"]"#)));
        assert!(!is_plugin_field(edit, Some(r#"/plugins set ["mail","to","me"]"#)));
        assert!(!is_plugin_field(edit, Some(r#"/plugins set ["mail","from",1]"#)));
        assert!(!is_plugin_field("/plugins", Some("x")) && !is_plugin_field(edit, None));
    }

    #[test]
    fn a_saved_session_is_named_with_its_computer_or_without() {
        let of = |text: &str| ATTACH.captures(text).map(|found| (found.at(1).map(str::to_string), found.at(2).unwrap().to_string()));
        assert_eq!(of("/attach studio.local:ab-1"), Some((Some("studio.local".into()), "ab-1".into())));
        assert_eq!(of("/Resume ab-1"), Some((None, "ab-1".into())));
        assert_eq!(of("/resume"), None);
        assert_eq!(of("/resume a b"), None);
    }
}
