//! How a message leaves the field (`submit`, `route`, `sendNow`, `composer-send-now.ts` and the queue's loop of
//! `composer.tsx`): to the agent, into its running turn, behind it in a queue, or to a thread of its own. A message that
//! was not taken comes back into the field with its files and the reason.

use std::sync::{Arc, LazyLock};
use std::time::Duration;

use ade_host::forge::ForgeKind;
use ade_host::ipc::{self, SessionAction};
use gpui_kit::{App, AppContext, AsyncWindowContext, ClipboardEntry, Context, Entity, SharedString, Task, WeakEntity, Window};
use onig::Regex;

use super::attachments::{Attachment, Sized, Source, check};
use super::commands::run_command;
use super::files::stored;
use super::goals;
use super::limits::length_problem;
use super::markdown::Edit;
use super::parts::Add;
use super::queue::{Entry, Held, Queue, next_id};
use super::send::{self, Enter, Place, UNKNOWN_CONTROL, after_refusal, canonical_command, is_command, is_lost_attachment};
use super::stash::{self, KeyAction, restore_into, restore_problem, stash};
use super::tokens::{MentionKind, mention_ranges, regex};
use super::view::{Composer, Submitted};
use super::{pastes, pull_request, shell_review, stash_drawer};
use crate::host;
use crate::i18n::tr_with;
use crate::prefs::FollowUp;
use crate::ui::bots::bots_to_ask;
use crate::ui::desktop::capture::{self, Mode};
use crate::ui::desktop::hotkey::fly;
use crate::ui::desktop::snapshots::Captured;
use crate::ui::desktop::star::record_prompt_sent;
use crate::ui::nav::{self, After, Go};
use crate::ui::sidebar;
use crate::ui::thread::conversation::Conversation;
use crate::ui::thread::ground;
use crate::ui::thread::rows::{Body, TurnEnd};
use crate::ui::voice::controller::Sound;

const GONE: &str = "The composer closed.";
const BUSY: &str = "The session is busy. Wait for the turn to finish, steer it or queue your message.";
const NOT_SENT: &str = "Couldn’t send. Your message is back in the box.";
const SHELL_ELSEWHERE: &str = "Enter shell commands directly in the composer without attachments.";

static TOKEN: LazyLock<Regex> = LazyLock::new(|| regex(r"(?i)\A\s*/usagefleet\s+\S"));
static IMAGE_TAG: LazyLock<Regex> = LazyLock::new(|| regex(r"\[Image #(\d+)\]"));

/// `/usagefleet` with its token behind it, which is never written into a draft.
pub fn is_token(text: &str) -> bool {
    TOKEN.find(text).is_some()
}

/// A recording as a file of the message.
pub fn sound(sound: &Sound) -> (Sized, Source) {
    let wav: Arc<[u8]> = sound.wav.clone().into();
    (Sized { name: sound.name.clone(), size: wav.len() as u64, kind: "audio/wav".into() }, Source::Bytes(wav))
}

/// What the message goes on to do once it is taken, None for the other keys.
fn after(intent: Option<Enter>) -> Option<After> {
    Some(match intent? {
        Enter::Background => After::Background,
        Enter::New => After::New,
        Enter::Next => After::Next,
        _ => return None,
    })
}

fn paths_of(files: &[Attachment]) -> Vec<String> {
    files.iter().filter_map(|file| file.path().map(str::to_string)).collect()
}

/// The conversation's own commands, which act on it and not on a thread beside it.
fn is_own(message: &str) -> bool {
    matches!(message.trim(), "/rewind" | "/detach")
}

/// Runs `act` on the composer. A session that was left has none: then the message goes no further.
pub(super) fn with<R>(this: &WeakEntity<Composer>, cx: &mut AsyncWindowContext, act: impl FnOnce(&mut Composer, &mut Window, &mut Context<Composer>) -> R) -> Result<R, String> {
    this.update_in(cx, act).map_err(|_| GONE.to_string())
}

/// The footer of the turn that `text` began, when nothing has answered it.
fn unanswered(conversation: &Conversation, text: &str) -> Option<(i64, Option<TurnEnd>)> {
    let mut footer = None;
    for row in conversation.rows().iter().rev() {
        match &row.body {
            Body::Note(_) => {}
            Body::Footer(end) if footer.is_none() => footer = Some((row.id, end.ended.clone())),
            Body::User { text: sent, .. } if sent == text => return footer,
            _ => return None,
        }
    }
    None
}

/// `[Image #n]` of a queued message, counted on from the `offset` pictures that stand before its own `count`.
fn renumber(text: &str, count: usize, offset: usize) -> String {
    IMAGE_TAG.replace_all(text, |tag: &onig::Captures| {
        let number = tag.at(1).and_then(|number| number.parse::<usize>().ok()).filter(|number| (1..=count).contains(number));
        number.map_or_else(|| tag.at(0).unwrap_or_default().to_string(), |number| format!("[Image #{}]", number + offset))
    })
}

fn images(files: &[Attachment]) -> usize {
    files.iter().filter(|file| file.is_image()).count()
}

/// How a step of a message goes on.
enum Step {
    Done,
    Wait(Task<Result<(), String>>),
    /// To the agent, with these words.
    On(String),
}

/// The ways of a message to the agent.
enum Sent {
    /// A command of the session or a goal: it is over when its task is.
    Ran(Task<Result<(), String>>),
    /// A turn; the draft it belongs to, for the suggestion after it.
    Turn(Task<Result<String, String>>, u64),
}

impl Composer {
    /// Its message is on its way to a new session: the field shows it and takes nothing.
    pub(super) fn locked(&self, cx: &App) -> bool {
        self.fresh.read(cx).held().is_some()
    }

    fn queue_has_clear(&self, cx: &App) -> bool {
        self.queue.read(cx).entries.iter().any(|entry| entry.text.trim() == "/clear" && entry.files.is_empty())
    }

    pub(super) fn enqueue(&mut self, text: String, files: Vec<Attachment>, shell: bool, cx: &mut Context<Self>) {
        enqueue(&self.queue, Entry { text, files, shell, ..Entry::default() }, cx);
    }

    /// A command that waits for the turn: once in the queue, however often it is asked for.
    pub(super) fn wait_for_turn(&mut self, command: &str, cx: &mut Context<Self>) {
        if !self.queue.read(cx).entries.iter().any(|entry| entry.text == command && entry.files.is_empty()) {
            self.enqueue(command.into(), Vec::new(), false, cx);
        }
    }

    // --- The form ----------------------------------------------------------------------------------------------------

    /// A sending key.
    pub(super) fn send(&mut self, intent: Enter, window: &mut Window, cx: &mut Context<Self>) {
        match intent {
            Enter::Newline | Enter::Swallow => return,
            Enter::SteerQueued => return self.steer_queued(window, cx),
            _ => {}
        }
        if self.queue.read(cx).editing.is_some() {
            return self.save_edit(window, cx);
        }
        let empty = self.field.read(cx).value(cx).trim().is_empty() && self.files.read(cx).list.is_empty();
        if intent == Enter::Now && empty {
            self.problem = SharedString::default();
            cx.spawn_in(window, async move |this, cx| {
                if let Err(problem) = send_all_now(&this, String::new(), Vec::new(), cx).await {
                    let _ = this.update(cx, |this, cx| this.report(problem, cx));
                }
            })
            .detach();
            return;
        }
        self.submit((intent != Enter::Send).then_some(intent), true, window, cx);
    }

    /// Sends what the field holds. `by_hand`: the user pressed a key or the button for exactly this text, which a shell
    /// command needs.
    pub(super) fn submit(&mut self, intent: Option<Enter>, by_hand: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.locked(cx) {
            return;
        }
        let shown = self.field.read(cx).value(cx);
        let named = |number: u64| mention_ranges(&shown, None).iter().any(|mention| mention.kind == MentionKind::PullRequest && mention.value == number.to_string());
        if self.pulls.iter().any(|number| named(*number)) {
            return self.announce("Still attaching the pull request. Send again when it is ready.", cx);
        }
        if self.queue.read(cx).editing.is_some() {
            return self.save_edit(window, cx);
        }
        if let Some(over) = length_problem(&self.field.read(cx).full(cx)) {
            return self.announce(over, cx);
        }
        if self.facts.state.served && self.direct_command(&shown, window, cx) {
            return self.announce("Message sent", cx);
        }
        if self.dictation.update(cx, |dictation, cx| dictation.send(cx)) {
            return;
        }
        let text = shown.trim().to_string();
        if text.is_empty() && self.files.read(cx).list.is_empty() {
            return;
        }
        if let Some(blocked) = self.files.read(cx).blocked(cx) {
            return self.announce(blocked, cx);
        }
        self.field.update(cx, |field, cx| field.set("", window, cx));
        let files = self.files.update(cx, |files, cx| files.take(cx));
        (self.problem, self.notice) = Default::default();
        (self.lost_retry, self.lost_stash) = (None, None);
        self.announce("Message sent", cx);
        cx.spawn_in(window, async move |this, cx| {
            let Err(problem) = deliver(&this, &text, files.clone(), intent, by_hand, cx).await else { return };
            let _ = this.update_in(cx, |this, window, cx| {
                if !files.is_empty() {
                    this.files.update(cx, |list, cx| list.restore(files, cx));
                }
                let written = this.field.read(cx).value(cx);
                let back = if written.is_empty() { text } else { format!("{text}\n{written}") };
                this.field.update(cx, |field, cx| field.set(back, window, cx));
                this.report(problem, cx);
                this.announce(NOT_SENT, cx);
            });
        })
        .detach();
    }

    /// What the form does with a submitted message before it is one for the agent.
    fn begin(&mut self, shown: &str, files: &[Attachment], intent: Option<Enter>, by_hand: bool, window: &mut Window, cx: &mut Context<Self>) -> Result<Step, String> {
        let facts = self.facts.clone();
        let served = facts.state.served;
        let full = pastes::expand(shown, &pastes::pastes_of(&self.id, cx).borrow());
        let message = if served && files.is_empty() { canonical_command(&full) } else { full };
        if self.queue.read(cx).editing.is_some() {
            return Err("A queued message is open in the composer. Update or cancel it first.".into());
        }
        if let Some(over) = length_problem(&message) {
            return Err(over);
        }
        let armed = { self.fresh.read(cx).armed() || self.fresh.read(cx).pending() };
        let held = facts.state.preparing.is_some() || facts.state.blocked.is_some();
        if !self.parallel.read(cx).values(&facts.config).is_empty() {
            if intent.is_some() || message.trim_start().starts_with('!') || is_command(&message) || armed {
                return Err("Send a regular message to multiple models or clear the selection.".into());
            }
            let sent = self.parallel.update(cx, |parallel, cx| parallel.submit(&facts.config, message, paths_of(files), cx));
            return Ok(Step::Wait(cx.spawn(async move |this, cx| {
                let notice = sent.await.map_err(|problem| problem.to_string())?;
                let _ = this.update(cx, |this, cx| this.note(notice, cx));
                Ok(())
            })));
        }
        let codex = facts.is_codex();
        let idle = !facts.private() && !self.busy(cx) && files.is_empty() && !held;
        let feedback = message.trim_start().strip_prefix("/feedback").filter(|rest| rest.is_empty() || rest.starts_with(char::is_whitespace));
        if let Some(reason) = feedback.filter(|_| codex) {
            if !idle || armed || self.feedback.is_some() {
                return Err("Send feedback from an idle, non-private Codex thread without attachments.".into());
            }
            self.ask_feedback(reason.trim(), window, cx);
            return Ok(Step::Done);
        }
        if codex && message.trim() == "/clear" {
            if !idle || !self.queue.read(cx).entries.is_empty() {
                return Err("Use /clear in an idle, non-private Codex thread without attachments or queued messages.".into());
            }
            return Ok(Step::Wait(self.start_again(true, cx)));
        }
        if served && message.starts_with('!') {
            if message.trim_start_matches('!').trim().is_empty() && files.is_empty() {
                return Ok(Step::Done);
            }
            if !files.is_empty() || !by_hand {
                return Err("Submit the command directly in the composer without attachments.".into());
            }
            if held || armed || self.queue_has_clear(cx) {
                return Err("Wait for the session to finish switching before running a command.".into());
            }
            self.enqueue(message, Vec::new(), true, cx);
            return Ok(Step::Done);
        }
        Ok(Step::On(message))
    }

    /// The agent of the session starts again, without what it knew when `fresh`.
    pub(super) fn start_again(&mut self, fresh: bool, cx: &mut Context<Self>) -> Task<Result<(), String>> {
        let id = self.id.clone();
        let again = host::blocking(move |app| ipc::restart_provider(app, id, None, Some(fresh)), cx);
        self.reload_after(again, cx)
    }

    /// Reads the thread again once another agent has it, and has it start now, so that its pickers show before the next
    /// prompt.
    pub(super) fn reload_after(&mut self, changed: Task<Result<(), String>>, cx: &mut Context<Self>) -> Task<Result<(), String>> {
        let (id, ground) = (self.id.clone(), self.ground.downgrade());
        cx.spawn(async move |_, cx| {
            changed.await?;
            let _ = ground.update(cx, |_, cx| cx.emit(ground::Said::Reload));
            cx.update(|cx| host::call(move |app| ipc::warm_session(app, id), cx)).await
        })
    }

    /// Sends a prompt of the thread again. The field, the draft and its attachments stay as they are.
    pub(super) fn retry_prompt(&mut self, prompt: String, nth: usize, paths: Vec<String>, window: &mut Window, cx: &mut Context<Self>) {
        // One at a time: a second click while the first is on its way would send the prompt twice.
        if std::mem::replace(&mut self.retrying, true) {
            return;
        }
        (self.problem, self.notice, self.lost_retry) = Default::default();
        cx.notify();
        let files: Vec<Attachment> = paths.iter().map(|path| stored(path)).collect();
        cx.spawn_in(window, async move |this, cx| {
            let sent = match length_problem(&prompt) {
                Some(over) => Err(over),
                None => route(&this, prompt.clone(), files, None, cx).await,
            };
            let _ = this.update(cx, |this, cx| {
                this.retrying = false;
                match sent {
                    Err(problem) if !paths.is_empty() && is_lost_attachment(&problem) => {
                        this.lost_retry = Some((prompt, nth));
                        cx.notify();
                    }
                    Err(problem) => this.report(problem, cx),
                    Ok(()) => {}
                }
            });
        })
        .detach();
    }

    /// Sends an answer the user picked by the rules of a typed one, without touching the draft. `taken` hears when it is
    /// out of the composer's hands: its turn ended, it waits in the queue, or it failed.
    pub fn answer(&mut self, text: String, taken: impl FnOnce(&mut App) + 'static, window: &mut Window, cx: &mut Context<Self>) {
        (self.problem, self.notice) = Default::default();
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let sent = route(&this, text, Vec::new(), None, cx).await;
            let _ = this.update(cx, |this, cx| {
                if let Err(problem) = sent {
                    this.report(problem, cx)
                }
            });
            let _ = cx.update(|_, cx| taken(cx));
        })
        .detach();
    }

    /// What the window does once the message is taken: the turn has started, or the send has resolved.
    pub(super) fn move_on(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((after, next)) = self.after_send.take() {
            self.advance(after, next, window, cx);
        }
    }

    fn advance(&self, after: After, next: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        nav::go(Go::Advance { lane: self.lane.then(|| self.id.clone()), after, next }, window, cx);
    }

    // --- The turn ----------------------------------------------------------------------------------------------------

    /// thread.stop: the turn ends, and the messages that wait stay until Resume.
    pub(super) fn stop_turn(&mut self, cx: &mut Context<Self>) {
        self.queue.update(cx, |queue, cx| {
            queue.pause();
            cx.notify();
        });
        let queue = self.queue.read(cx);
        let nothing = queue.entries.is_empty() && queue.editing.is_none() && self.field.read(cx).value(cx).is_empty() && self.files.read(cx).list.is_empty();
        let conversation = self.conversation.read(cx);
        if let Some(sent) = self.submitted.as_mut().filter(|_| nothing)
            && let Some((footer, None)) = unanswered(conversation, &sent.text)
        {
            sent.cancelled = Some(footer);
        }
        let stopped = self.cancel(false, cx);
        cx.spawn(async move |this, cx| {
            if let Err(problem) = stopped.await {
                let _ = this.update(cx, |this, cx| {
                    if let Some(sent) = &mut this.submitted {
                        sent.cancelled = None;
                    }
                    this.report(problem, cx);
                });
            }
        })
        .detach();
    }

    /// Ends the turn; `replace` when a message takes its place.
    fn cancel(&self, replace: bool, cx: &App) -> Task<Result<(), String>> {
        let id = self.id.clone();
        host::blocking(move |app| ipc::cancel_turn(app, id, replace.then_some(true)), cx)
    }

    /// The turn is over. A prompt that was stopped before its answer comes back, into a field nothing was typed in since.
    pub(super) fn give_back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(sent) = self.submitted.take() else { return };
        let Some(cancelled) = sent.cancelled else { return };
        let ended = unanswered(self.conversation.read(cx), &sent.text);
        let given = ended.is_some_and(|(footer, end)| footer == cancelled && end.is_some_and(|end| end.reason == "cancelled"));
        if !given || self.locked(cx) || !self.field.read(cx).value(cx).is_empty() || !self.files.read(cx).list.is_empty() {
            return;
        }
        self.field.update(cx, |field, cx| field.set(sent.text, window, cx));
        // They upload again: what a sent message named belongs to it.
        let files = sent.files.into_iter().map(|file| (file.sized, file.source)).collect();
        self.files.update(cx, |list, cx| list.add(files, cx));
        self.focus_field(window, cx);
    }

    /// Queue and Steer beside the round button: the draft goes to the server's queue or into its turn.
    pub(super) fn join_turn(&mut self, action: SessionAction, window: &mut Window, cx: &mut Context<Self>) {
        let shown = self.field.read(cx).value(cx);
        let (id, full) = (self.id.clone(), self.field.read(cx).full(cx));
        self.set_mid_turn(true, cx);
        let sent = host::call(move |app| ipc::session_action(app, id, action, full), cx);
        cx.spawn_in(window, async move |this, cx| {
            let sent = sent.await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.set_mid_turn(false, cx);
                match sent {
                    Err(problem) => this.report(problem, cx),
                    Ok(_) if this.field.read(cx).value(cx) == shown => this.field.update(cx, |field, cx| field.set("", window, cx)),
                    Ok(_) => {}
                }
            });
        })
        .detach();
    }

    // --- The queue ---------------------------------------------------------------------------------------------------

    /// The queue goes one message at a time while the agent is idle and nothing holds it.
    pub(super) fn pump(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let state = &self.facts.state;
        if state.offline || state.preparing.is_some() || state.blocked.is_some() || self.in_flight || self.sending_now {
            return;
        }
        let idle = !self.busy(cx);
        let Some(entry) = self.queue.read(cx).next(idle).cloned() else { return };
        if entry.shell && (self.panel || self.waiting || self.facts.asks) {
            return;
        }
        self.in_flight = true;
        self.queue.update(cx, |queue, cx| {
            queue.take(entry.id);
            cx.notify();
        });
        let queue = self.queue.clone();
        let (facts, before) = (self.facts.clone(), self.last_footer(cx).map_or(-1, |(id, _)| id));
        cx.spawn_in(window, async move |this, cx| {
            let sent = send_entry(&this, &entry, before, cx).await;
            if let Err(problem) = sent {
                // Between two server turns the first can be seen to end before the second starts. Only a refusal before
                // anything ran is safe to try again: a failed connection never is.
                let waits = entry.shell || (is_command(&entry.text) && facts.waits(&entry.text));
                let again = facts.state.served && entry.files.is_empty() && waits && problem == BUSY;
                if again && this.read_with(cx, |this, _| this.deferred != Some(entry.id)).unwrap_or(false) {
                    let id = entry.id;
                    queue.update(cx, |queue, cx| {
                        queue.defer(entry);
                        cx.notify();
                    });
                    let _ = this.update(cx, |this, _| this.deferred = Some(id));
                    // The command stays visible and can be edited while the start of the turn is on its way here.
                    cx.background_executor().timer(Duration::from_millis(200)).await;
                } else {
                    // Any other error holds the queue for the user.
                    restore(&queue, entry, &problem, cx);
                    let _ = this.update(cx, |this, cx| this.report(problem, cx));
                }
            }
            let _ = this.update_in(cx, |this, window, cx| {
                this.in_flight = false;
                this.changed(window, cx);
            });
        })
        .detach();
    }

    /// The entry can join the running turn: words alone, in a served session.
    pub(super) fn steerable(&self, entry: &Entry<Attachment>) -> bool {
        self.facts.state.served && entry.files.is_empty() && !is_command(&entry.text) && !entry.text.trim_start().starts_with('!')
    }

    pub(super) fn send_entry_now(&mut self, id: u64, cx: &mut Context<Self>) {
        self.problem = SharedString::default();
        cx.notify();
        let state = &self.facts.state;
        let editing = self.queue.read(cx).editing.as_ref().is_some_and(|(editing, _)| *editing == id);
        if state.offline || state.preparing.is_some() || state.blocked.is_some() || editing || self.steering.contains(&id) {
            return;
        }
        let Some(entry) = self.queue.read(cx).get(id).cloned() else { return };
        let queue = self.queue.clone();
        if let Some(asked) = self.ask_bot(&entry.text, &entry.files, cx) {
            queue.update(cx, |queue, cx| {
                queue.take(id);
                cx.notify();
            });
            cx.spawn(async move |this, cx| {
                if let Err(problem) = asked.await {
                    restore(&queue, entry, &problem, cx);
                    let _ = this.update(cx, |this, cx| this.report(problem, cx));
                }
            })
            .detach();
            return;
        }
        let busy = self.busy(cx);
        if busy && self.steerable(&entry) {
            self.steering.insert(id);
            let session = self.id.clone();
            let sent = host::call(move |app| ipc::session_action(app, session, SessionAction::Steer, entry.text), cx);
            cx.spawn(async move |this, cx| {
                let sent = sent.await;
                if sent.is_ok() {
                    queue.update(cx, |queue, cx| {
                        queue.take(id);
                        cx.notify();
                    });
                }
                let _ = this.update(cx, |this, cx| {
                    this.steering.remove(&id);
                    if let Err(problem) = sent {
                        this.report(problem, cx);
                    }
                });
            })
            .detach();
            return;
        }
        queue.update(cx, |queue, cx| {
            queue.bring_to_front(id);
            queue.resume();
            cx.notify();
        });
        // An agent that cannot be steered ends its turn for this message; the rest of the queue follows it.
        if busy {
            self.replace_turn(cx);
        }
    }

    fn replace_turn(&mut self, cx: &mut Context<Self>) {
        let stopped = self.cancel(true, cx);
        cx.spawn(async move |this, cx| {
            if let Err(problem) = stopped.await {
                let _ = this.update(cx, |this, cx| this.report(problem, cx));
            }
        })
        .detach();
    }

    pub(super) fn steer_queued(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(first) = self.queue.read(cx).entries.first().map(|entry| entry.id) {
            self.send_entry_now(first, cx);
        }
    }

    /// Opens a queued message in the field; the draft that was there comes back when the edit ends.
    pub(super) fn edit_entry(&mut self, id: u64, window: &mut Window, cx: &mut Context<Self>) {
        let held = Held { text: self.field.read(cx).value(cx).to_string(), files: Vec::new() };
        let opened = self.queue.update(cx, |queue, cx| {
            cx.notify();
            queue.edit(id, held).map(|entry| entry.text.clone())
        });
        if let Some(text) = opened {
            self.field.update(cx, |field, cx| field.set(text, window, cx));
            self.focus_field(window, cx);
        }
    }

    pub(super) fn save_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(editing) = self.queue.read(cx).editing.as_ref().map(|(id, _)| *id) else { return };
        let value = self.field.read(cx).full(cx).trim().to_string();
        if let Some(over) = length_problem(&value) {
            return self.report(over, cx);
        }
        let held = self.queue.update(cx, |queue, cx| {
            cx.notify();
            let files = queue.get(editing).map(|entry| entry.files.clone()).unwrap_or_default();
            queue.save(value, files)
        });
        self.problem = SharedString::default();
        self.put_back(held, window, cx);
        self.focus_field(window, cx);
    }

    pub(super) fn cancel_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let held = self.queue.update(cx, |queue, cx| {
            cx.notify();
            queue.cancel()
        });
        self.put_back(held, window, cx);
    }

    pub(super) fn put_back(&mut self, held: Option<Held<Attachment>>, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(held) = held {
            self.field.update(cx, |field, cx| field.set(held.text, window, cx));
        }
    }

    /// Takes back what waits at the server and in the window, into the field. The server gives its messages up before the
    /// next batch of tools, all at once; only what it did give up comes back.
    pub(super) fn recall_follow_ups(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let state = &self.facts.state;
        if self.recalling || state.offline || state.preparing.is_some() || self.queue.read(cx).editing.is_some() || self.facts.asks {
            return;
        }
        self.recalling = true;
        let (id, queue) = (self.id.clone(), self.queue.clone());
        let recalled = host::call(move |app| ipc::session_action(app, id, SessionAction::RecallFollowUps, String::new()), cx);
        cx.spawn_in(window, async move |this, cx| {
            let recalled = recalled.await.map(|reply| reply.draft.filter(|draft| !draft.is_empty()));
            let editing = queue.read_with(cx, |queue, _| queue.editing.is_some());
            if this.upgrade().is_none() || editing {
                if let Ok(Some(text)) = recalled {
                    queue.update(cx, |queue, cx| {
                        queue.restore(Entry { id: next_id::<Attachment>(cx), text, ..Entry::default() }, "Withdrawn messages are ready to edit.".into());
                        cx.notify();
                    });
                }
                let _ = this.update(cx, |this, _| this.recalling = false);
                return;
            }
            let _ = this.update_in(cx, |this, window, cx| {
                this.recalling = false;
                match recalled {
                    Ok(draft) => this.take_back(draft, window, cx),
                    Err(problem) => this.report(problem, cx),
                }
            });
        })
        .detach();
    }

    fn take_back(&mut self, draft: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        let entries = self.queue.read(cx).entries.clone();
        let files: Vec<Attachment> = entries.iter().flat_map(|entry| entry.files.clone()).collect();
        let (mut others, mut refused) = (self.files.read(cx).sizes(), None);
        for file in &files {
            refused = refused.or_else(|| check(&file.sized, &others, true));
            others.push(file.sized.clone());
        }
        let value = self.field.read(cx).value(cx).to_string();
        let mut next = draft.as_deref().map_or_else(|| value.clone(), |draft| restore_into(&value, draft));
        if let Some(reason) = refused {
            self.note(format!("Queued attachments were left in the queue. {reason}"), cx);
            if draft.is_none() {
                return;
            }
        } else {
            let mut offset = images(&self.files.read(cx).list);
            for entry in &entries {
                let count = images(&entry.files);
                let part = renumber(&entry.text, count, offset);
                if !part.is_empty() {
                    next = restore_into(&next, &part);
                }
                offset += count;
            }
            self.files.update(cx, |list, cx| list.add(files.into_iter().map(|file| (file.sized, file.source)).collect(), cx));
            self.queue.update(cx, |queue, cx| {
                entries.iter().for_each(|entry| drop(queue.take(entry.id)));
                cx.notify();
            });
        }
        self.field.update(cx, |field, cx| field.set(next, window, cx));
        self.focus_field(window, cx);
    }

    // --- The stash ---------------------------------------------------------------------------------------------------

    pub(super) fn restore_stash(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let (all, now) = (stash(cx), stash_drawer::now());
        let Some(entry) = all.read(cx).list.iter().find(|entry| entry.id == id).cloned() else { return };
        if self.locked(cx) {
            return;
        }
        if !entry.can_restore(&self.facts.environment(), &self.id) {
            let words = if entry.files.is_empty() {
                "This prompt names a key saved on another computer. Secure the key again on this one, or restore the prompt on the original host."
            } else {
                "Restore this prompt on the original host to use its attachments."
            };
            return self.note(words, cx);
        }
        // Its files join the ones the composer holds, in one message: when they do not fit, both stay where they are.
        let joins = if all.read(cx).has_files(id, now) { entry.files.clone() } else { Vec::new() };
        if let Some(misfit) = restore_problem(&self.files.read(cx).sizes(), &joins, true) {
            return self.note(misfit, cx);
        }
        let Some((entry, files)) = all.update(cx, |stash, cx| stash.take(id, now, cx)) else { return };
        self.drawer.update(cx, |drawer, cx| drawer.toggle(false, cx));
        self.notice = SharedString::default();
        let folded = pastes::fold(&entry.text, &pastes::pastes_of(&self.id, cx).borrow());
        let next = restore_into(&self.field.read(cx).value(cx), &folded);
        self.field.update(cx, |field, cx| field.set(next, window, cx));
        self.focus_field(window, cx);
        match files {
            None => self.lost_stash = Some(entry.files.iter().map(|file| file.name.as_str()).collect::<Vec<_>>().join(", ").into()),
            // As new files: they upload again, into this session.
            Some(files) => self.files.update(cx, |list, cx| list.add(files.into_iter().map(|file| (file.sized, file.source)).collect(), cx)),
        }
        cx.notify();
    }

    /// composer.stash: sets the draft aside, or takes one out into an empty field.
    pub(super) fn stash_key(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let all = stash(cx);
        let full = self.field.read(cx).full(cx);
        let empty = full.trim().is_empty() && self.files.read(cx).list.is_empty();
        match stash::key_action(empty, all.read(cx).list.len()) {
            KeyAction::None => {}
            KeyAction::Menu => self.drawer.update(cx, |drawer, cx| drawer.toggle(true, cx)),
            KeyAction::Restore => {
                if let Some(only) = all.read(cx).list.first().map(|entry| entry.id.clone()) {
                    self.restore_stash(&only, window, cx);
                }
            }
            KeyAction::Stash if self.queue.read(cx).editing.is_some() => self.note("Update or cancel the queued message before stashing.", cx),
            KeyAction::Stash => {
                let draft = stash::Draft {
                    text: full,
                    files: self.files.read(cx).list.clone(),
                    session: self.id.clone(),
                    environment: Some(self.facts.environment()),
                    private: self.facts.private() || self.facts.untraced(),
                };
                if let Err(refused) = all.update(cx, |stash, cx| stash.add(draft, stash_drawer::now(), cx)) {
                    return self.note(refused, cx);
                }
                self.notice = SharedString::default();
                self.files.update(cx, |files, cx| drop(files.take_all(cx)));
                self.field.update(cx, |field, cx| field.set("", window, cx));
                self.announce("Prompt stashed.", cx);
            }
        }
    }

    // --- What joins the message --------------------------------------------------------------------------------------

    /// Gets the pull request as a file. The host can take longer than the user takes to press Enter: until the file is
    /// here the message waits, so that it never goes out as a bare number.
    pub(super) fn attach_pull_request(&mut self, number: u64, window: &mut Window, cx: &mut Context<Self>) {
        let name = pull_request::file_name(number);
        let has = move |this: &Composer, cx: &App| this.files.read(cx).list.iter().any(|file| file.sized.name == pull_request::file_name(number));
        if has(self, cx) || !self.pulls.insert(number) {
            return;
        }
        let id = self.id.clone();
        let read = host::call(move |app| async move { ade_host::forge::forge_item(app.state(), id, ForgeKind::PullRequests, number).await }, cx);
        cx.spawn_in(window, async move |this, cx| {
            let item = read.await;
            let _ = this.update(cx, |this, cx| {
                this.pulls.remove(&number);
                let value = this.field.read(cx).value(cx);
                let named = mention_ranges(&value, None).iter().any(|mention| mention.kind == MentionKind::PullRequest && mention.value == number.to_string());
                if !named || has(this, cx) {
                    return;
                }
                let item = match item {
                    Ok(item) => item,
                    Err(problem) => return this.report(problem, cx),
                };
                let state = Some(item.state.as_str()).filter(|state| !state.is_empty());
                let bytes: Arc<[u8]> = pull_request::document(number, &item.item, &item.patch, state).into_bytes().into();
                let sized = Sized { name, size: bytes.len() as u64, kind: "text/markdown".into() };
                this.files.update(cx, |files, cx| files.add(vec![(sized, Source::Bytes(bytes))], cx));
                if item.patch.trim().is_empty() {
                    let words = tr_with("No diff was returned for #{number}. The attachment contains only the pull request details.", &[("number", &number)], cx);
                    this.note(words, cx);
                }
            });
        })
        .detach();
    }

    /// Ctrl+V of the CLI: the picture on the clipboard, with its number where the caret is.
    pub(super) fn paste_image(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.locked(cx) {
            return;
        }
        let image = cx.read_from_clipboard().and_then(|item| item.into_entries().find_map(|entry| if let ClipboardEntry::Image(image) = entry { Some(image) } else { None }));
        let Some(image) = image else { return self.note("No image in the clipboard", cx) };
        let number = images(&self.files.read(cx).list) + 1;
        let kind = image.format().mime_type();
        let bytes: Arc<[u8]> = image.bytes().into();
        let sized = Sized { name: format!("clipboard-{number}.{}", kind.trim_start_matches("image/")), size: bytes.len() as u64, kind: kind.into() };
        if let Some(refused) = check(&sized, &self.files.read(cx).sizes(), true) {
            return self.note(refused, cx);
        }
        self.notice = SharedString::default();
        self.files.update(cx, |files, cx| files.add(vec![(sized, Source::Bytes(bytes))], cx));
        let (_, selection) = self.field.read(cx).text(cx);
        self.field.update(cx, |field, cx| field.insert(&format!("[Image #{number}] "), selection, window, cx));
    }

    fn captured(&mut self, files: Vec<Captured>, note: Option<&str>, flies: bool, window: &mut Window, cx: &mut Context<Self>) {
        let picture = files.iter().find(|file| flies && file.mime == "image/png").cloned();
        let files = files.into_iter().map(|file| (Sized { name: file.name, size: file.bytes.len() as u64, kind: file.mime }, Source::Bytes(file.bytes.into()))).collect();
        self.files.update(cx, |list, cx| list.add(files, cx));
        if let Some(note) = note {
            self.say_folder(note, cx);
        }
        // Only a picture that joined the message is shown on its way there.
        let picture = picture.filter(|picture| self.files.read(cx).list.iter().any(|file| file.sized.name == picture.name));
        if let Some((picture, place)) = picture.zip(self.place) {
            fly(&picture, place, window, cx);
        }
    }

    /// An entry of the add menu.
    pub(super) fn add(&mut self, what: Add, window: &mut Window, cx: &mut Context<Self>) {
        let this = cx.weak_entity();
        match what {
            Add::Files => super::files::choose(cx, move |files, cx| {
                let _ = this.update(cx, |this, cx| {
                    this.lost_stash = None;
                    this.files.update(cx, |list, cx| list.add(files, cx));
                    cx.notify();
                });
            }),
            Add::Folder => self.choose_folder(window, cx),
            Add::Capture(mode) => capture::capture(mode, move |files, note, window, cx| drop(this.update(cx, |this, cx| this.captured(files, note, mode == Mode::Window, window, cx))), window, cx),
            Add::Record => capture::record(move |file, window, cx| drop(this.update(cx, |this, cx| this.captured(vec![file], None, false, window, cx))), window, cx),
            Add::Audio => crate::ui::voice::recorder::record_audio(
                move |taken, _, cx| {
                    let _ = this.update(cx, |this, cx| this.files.update(cx, |list, cx| list.add(vec![sound(&taken)], cx)));
                },
                window,
                cx,
            ),
            Add::Annotate => self.annotate(window, cx),
            Add::Mention(name) => {
                let (value, selection) = self.field.read(cx).text(cx);
                let apart = value[..selection.start].chars().next_back().is_some_and(|before| !before.is_whitespace());
                let words = format!("{}@{name} ", if apart { " " } else { "" });
                self.field.update(cx, |field, cx| field.insert(&words, selection, window, cx));
                self.focus_field(window, cx);
            }
        }
    }

    fn choose_folder(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.facts.remote() {
            return self.add_folders(Vec::new(), window, cx);
        }
        let asked = host::choose(gpui_kit::PathPromptOptions { files: false, directories: true, multiple: false, prompt: None }, cx);
        cx.spawn_in(window, async move |this, cx| {
            let chosen = asked.await;
            let _ = this.update_in(cx, |this, window, cx| match chosen {
                Ok(folders) if folders.is_empty() => {}
                Ok(folders) => this.add_folders(folders, window, cx),
                Err(_) => this.say_folder("Could not open the folder chooser.", cx),
            });
        })
        .detach();
    }

    /// Names folders in the message, as they are: nothing in them is read or uploaded.
    pub(super) fn add_folders(&mut self, folders: Vec<std::path::PathBuf>, window: &mut Window, cx: &mut Context<Self>) {
        if self.facts.remote() {
            return self.say_folder("Local folders cannot be attached to a remote session. Choose a folder on that host instead.", cx);
        }
        let paths: Option<Vec<&str>> = folders.iter().map(|path| path.to_str().filter(|path| !path.contains(['\0', '\r', '\n']))).collect();
        let Some(paths) = paths else { return self.say_folder("This folder name cannot be inserted into a message.", cx) };
        if paths.is_empty() || self.locked(cx) {
            return;
        }
        let value = self.field.read(cx).value(cx);
        let apart = if value.is_empty() || value.ends_with(char::is_whitespace) { "" } else { " " };
        let next = format!("{value}{apart}{} ", paths.iter().map(|path| format!("@{path}")).collect::<Vec<_>>().join(" "));
        let end = next.len();
        self.field.update(cx, |field, cx| field.apply(Edit::at(next, end), window, cx));
        self.announce(if paths.len() == 1 { "Folder attached." } else { "Folders attached." }, cx);
    }
}

pub(super) fn enqueue(queue: &Entity<Queue<Attachment>>, entry: Entry<Attachment>, cx: &mut App) {
    let id = next_id::<Attachment>(cx);
    queue.update(cx, |queue, cx| {
        queue.enqueue(Entry { id, ..entry });
        cx.notify();
    });
}

fn restore<C: AppContext>(queue: &Entity<Queue<Attachment>>, entry: Entry<Attachment>, problem: &str, cx: &mut C) {
    queue.update(cx, |queue, cx| {
        queue.restore(entry, problem.into());
        cx.notify();
    });
}

/// What the form does with a submitted message. An error puts the message and its files back in the field.
async fn deliver(this: &WeakEntity<Composer>, shown: &str, files: Vec<Attachment>, intent: Option<Enter>, by_hand: bool, cx: &mut AsyncWindowContext) -> Result<(), String> {
    let message = match with(this, cx, |this, window, cx| this.begin(shown, &files, intent, by_hand, window, cx))?? {
        Step::Done => return Ok(()),
        Step::Wait(task) => return task.await,
        Step::On(message) => message,
    };
    route(this, message, files, intent, cx).await?;
    // A turn may have run meanwhile, and a new draft may hold the same paste, put back from the kill ring.
    let _ = this.update(cx, |this, cx| {
        let editing = this.queue.read(cx).editing.as_ref().map(|(_, held)| held.text.clone()).unwrap_or_default();
        let kept = format!("{}\n{editing}", this.field.read(cx).value(cx));
        pastes::drop_sent(shown, &mut pastes::pastes_of(&this.id, cx).borrow_mut(), &kept);
    });
    Ok(())
}

/// Takes a message by the composer's rules, whether the form submitted it or the thread asks for it again: a side
/// question leaves, a fresh start begins, an idle session starts a turn, a running one is steered or the message waits.
/// An error says why it was not taken.
async fn route(this: &WeakEntity<Composer>, message: String, files: Vec<Attachment>, intent: Option<Enter>, cx: &mut AsyncWindowContext) -> Result<(), String> {
    let (id, queue) = with(this, cx, |this, _, _| (this.id.clone(), this.queue.clone()))?;
    let left = with(this, cx, |this, window, cx| -> Result<Option<Task<Result<(), String>>>, String> {
        let state = this.facts.state.clone();
        if state.served && message.trim_start().starts_with('!') {
            return Err(SHELL_ELSEWHERE.into());
        }
        if state.served && is_token(&message) {
            return Err("Use /usagefleet without arguments to update the token privately.".into());
        }
        // A held prompt joins the session's queue, with its uploaded files.
        if state.preparing.is_some() && state.blocked.is_none() {
            this.enqueue(message.clone(), files.clone(), false, cx);
            return Ok(Some(Task::ready(Ok(()))));
        }
        // Before anything else has the message: a side question is never queued behind a turn or steered into it.
        Ok(this.leaves(&message, &files, window, cx))
    })??;
    if let Some(left) = left {
        return left.await;
    }

    let command = files.is_empty() && is_command(&message) && with(this, cx, |this, _, _| this.facts.state.served)?;
    let started = with(this, cx, |this, _, cx| -> Result<_, String> {
        if command {
            return Ok(None);
        }
        if this.fresh.read(cx).pending() || this.queue_has_clear(cx) {
            return Err("Wait for /clear to finish before sending. Your draft is still here.".into());
        }
        if !this.fresh.read(cx).armed() {
            return Ok(None);
        }
        this.not_blocked()?;
        Ok(Some(this.fresh.update(cx, |fresh, cx| fresh.send(message.clone(), paths_of(&files), cx))))
    })??;
    if let Some(started) = started {
        started.await?;
        let _ = cx.update(|window, cx| record_prompt_sent(window, cx));
        return Ok(());
    }

    if with(this, cx, |this, _, _| this.goal(&message, files.len()))??.is_some() && goal(this, &message, &files, intent, cx).await? {
        return Ok(());
    }

    let after = after(intent);
    let idle = with(this, cx, |this, window, cx| {
        if this.busy(cx) {
            return None;
        }
        // The messages that wait go first: a new one continues a held queue, behind them. A command is no message.
        if !this.queue.read(cx).entries.is_empty() && !command {
            this.enqueue(message.clone(), files.clone(), false, cx);
            return Some(false);
        }
        this.after_send = after.map(|after| (after, (after == After::Next).then(|| sidebar::next_after(&this.id, window, cx)).flatten()));
        Some(true)
    })?;
    if let Some(sends) = idle {
        if sends {
            let sent = send_now(this, &message, &files, cx).await;
            let _ = this.update_in(cx, |this, window, cx| if sent.is_ok() { this.move_on(window, cx) } else { this.after_send = None });
            return sent;
        }
        return Ok(());
    }

    if intent == Some(Enter::Now) && send_all_now(this, message.clone(), files.clone(), cx).await? {
        return Ok(());
    }
    let alternate = intent == Some(Enter::Alternate);
    let taken = |this: &WeakEntity<Composer>, cx: &mut AsyncWindowContext| {
        if let Some(after) = after {
            let _ = this.update_in(cx, |this, window, cx| this.advance(after, None, window, cx));
        }
    };
    let (setting, steers, plan) = with(this, cx, |this, _, cx| {
        let served = this.facts.state.served;
        let waiting = !this.queue.read(cx).entries.is_empty();
        // A slash command is a private control: it waits for the turn and is never steered into it.
        if command || (served && waiting) {
            return (None, false, None);
        }
        let setting = this.follow_up(cx);
        let words = files.is_empty() && !message.trim_start().starts_with('/');
        let steers = !this.facts.asks && words && !waiting && this.facts.claude_steer() && (setting == FollowUp::Steer) != alternate;
        (Some(crate::prefs::get(cx).follow_up_override), steers, Some(send::follow_up(setting, alternate, served, files.len())))
    })?;
    let wait = |cx: &mut AsyncWindowContext| {
        let entry = Entry { text: message.clone(), files: files.clone(), ..Entry::default() };
        let _ = cx.update(|_, cx| enqueue(&queue, entry, cx));
    };
    let (Some(chosen), Some(plan)) = (setting, plan) else {
        wait(cx);
        return Ok(());
    };
    if steers {
        let (id, text) = (id.clone(), message.clone());
        let steered = cx.update(|_, cx| host::call(move |app| ipc::claude_steer(app, id, text), cx)).map_err(|_| GONE)?;
        if steered.await? {
            taken(this, cx);
            return Ok(());
        }
    }
    if plan.place == Place::Window {
        wait(cx);
        if let Some(notice) = plan.notice {
            let _ = this.update(cx, |this, cx| this.note(notice, cx));
        }
        return Ok(());
    }
    let action = match (chosen, plan.action) {
        (true, FollowUp::Steer) => SessionAction::Steer,
        (true, _) => SessionAction::Queue,
        (false, _) if alternate => SessionAction::AlternateFollowUp,
        (false, _) => SessionAction::FollowUp,
    };
    if let Err(reason) = to_session(&id, action, &message, cx).await {
        match after_refusal(&reason, action) {
            None => return Err(reason),
            Some(Place::Window) => {
                wait(cx);
                return Ok(());
            }
            Some(Place::Server) => to_session(&id, SessionAction::Queue, &message, cx).await?,
        }
    }
    taken(this, cx);
    Ok(())
}

async fn to_session(id: &str, action: SessionAction, text: &str, cx: &mut AsyncWindowContext) -> Result<(), String> {
    let (id, text) = (id.to_string(), text.to_string());
    let sent = cx.update(|_, cx| host::call(move |app| ipc::session_action(app, id, action, text), cx)).map_err(|_| GONE)?;
    sent.await.map(|_| ())
}

/// Sends `text` into the running turn, or behind the messages that already wait at the server.
async fn steer_into(id: &str, text: &str, cx: &mut AsyncWindowContext) -> Result<(), String> {
    match to_session(id, SessionAction::Steer, text, cx).await {
        // Only a refusal before anything ran is safe to queue: a failed connection is never sent again.
        Err(reason) if after_refusal(&reason, SessionAction::Steer) == Some(Place::Server) => to_session(id, SessionAction::Queue, text, cx).await,
        sent => sent,
    }
}

/// A goal for an agent that is not Agent's own. False when the message goes on as any other.
async fn goal(this: &WeakEntity<Composer>, message: &str, files: &[Attachment], intent: Option<Enter>, cx: &mut AsyncWindowContext) -> Result<bool, String> {
    let (goal, codex, busy) = with(this, cx, |this, _, cx| (this.goal(message, files.len()), this.facts.goals == Some(goals::Adapter::Codex), this.busy(cx)))?;
    let Some(goal) = goal? else { return Ok(false) };
    if !goal.action.starts() && codex {
        let answer = with(this, cx, |this, _, cx| this.codex_goal(goal.action.id().into(), goal.objective.clone(), cx))?.await?;
        let _ = this.update(cx, |this, cx| this.note(answer, cx));
        return Ok(true);
    }
    if !busy {
        return Ok(false);
    }
    let interrupts = with(this, cx, |this, _, cx| {
        let before = this.conversation.read(cx).rows().iter().rev().find_map(|row| row.prompt().map(goals::parse)).flatten();
        let ends = goal.action != goals::Action::Status && before.is_some_and(|before| before.action.starts());
        let queued = !this.queue.read(cx).entries.is_empty() || (this.follow_up(cx) == FollowUp::Queue) != (intent == Some(Enter::Alternate));
        (goal.action.starts() || ends) && !queued && !this.facts.asks
    })?;
    if interrupts {
        if codex {
            with(this, cx, |this, _, cx| this.codex_goal(format!("check_{}", goal.action.id()), goal.objective.clone(), cx))?.await?;
        }
        let stopped = this.update(cx, |this, cx| this.cancel(true, cx)).map_err(|_| "The session changed before the goal could start.")?;
        stopped.await?;
    }
    let _ = this.update(cx, |this, cx| this.enqueue(message.into(), files.to_vec(), false, cx));
    Ok(true)
}

/// Sends one message now: a command of the served session runs, anything else starts a turn.
async fn send_now(this: &WeakEntity<Composer>, message: &str, files: &[Attachment], cx: &mut AsyncWindowContext) -> Result<(), String> {
    let sent = with(this, cx, |this, window, cx| {
        let sent = this.start_sending(message, files, window, cx)?;
        this.sending = true;
        this.changed(window, cx);
        Ok::<_, String>(sent)
    })??;
    let result = match sent {
        Sent::Ran(task) => task.await,
        Sent::Turn(task, turn) => match task.await {
            Err(problem) => Err(problem),
            Ok(reason) => {
                // From here on the message is sent: nothing gives it back, whatever happened to the composer.
                let _ = this.update_in(cx, |this, window, cx| this.sent(reason, turn, message, window, cx));
                Ok(())
            }
        },
    };
    let _ = this.update_in(cx, |this, window, cx| {
        this.sending = false;
        this.changed(window, cx);
    });
    result
}

/// A queued message goes.
async fn send_entry(this: &WeakEntity<Composer>, entry: &Entry<Attachment>, before: i64, cx: &mut AsyncWindowContext) -> Result<(), String> {
    if entry.shell {
        let asked = with(this, cx, |this, window, cx| {
            if !this.facts.state.served || !entry.files.is_empty() || !entry.text.starts_with('!') {
                return Err("Review the shell command in the original local session.".to_string());
            }
            Ok(shell_review::run(this.id.clone(), entry.text.clone(), window, cx))
        })??;
        asked.await?;
        // The host acknowledges the command before its turn shows, and a short one can end in between: the queue waits
        // for the footer after this one.
        let _ = this.update(cx, |this, _| this.shell_after = Some(before));
        return Ok(());
    }
    // A queued message edited into work for a bot or a side question leaves as one.
    match with(this, cx, |this, window, cx| this.leaves(&entry.text, &entry.files, window, cx))? {
        Some(left) => left.await,
        None => send_now(this, &entry.text, &entry.files, cx).await,
    }
}

/// The CLI's Ctrl+Enter: the draft and everything that waits go into the running turn at once; a command or subagent goes
/// on in the background. False for a shell or slash command, which only joins the queue, as in the CLI.
async fn send_all_now(this: &WeakEntity<Composer>, message: String, files: Vec<Attachment>, cx: &mut AsyncWindowContext) -> Result<bool, String> {
    if message.trim_start().starts_with('!') || (is_command(&message) && files.is_empty()) {
        return Ok(false);
    }
    let waiting = with(this, cx, |this, _, cx| -> Result<_, String> {
        if this.sending_now {
            return Err("The waiting messages are already on their way.".into());
        }
        let waiting = this.queue.read(cx).entries.clone();
        if !files.is_empty() || !waiting.iter().all(|entry| this.steerable(entry)) {
            // Files and commands need a turn of their own: this one ends for them, and the queue goes on.
            if !message.trim().is_empty() || !files.is_empty() {
                this.enqueue(message.clone(), files.clone(), false, cx);
            }
            this.queue.update(cx, |queue, cx| {
                queue.resume();
                cx.notify();
            });
            // The message waits in the queue now, so a refused stop only says so.
            this.replace_turn(cx);
            return Ok(None);
        }
        this.sending_now = true;
        Ok(Some(waiting.into_iter().map(|entry| entry.id).collect::<Vec<_>>()))
    })??;
    let Some(waiting) = waiting else { return Ok(true) };
    let sent = send_waiting(this, waiting, &message, cx).await;
    let _ = this.update_in(cx, |this, window, cx| {
        this.sending_now = false;
        // Messages written meanwhile waited for this.
        this.changed(window, cx);
    });
    sent.map(|()| true)
}

/// Sends everything that waits, and then `message`, into the running turn. Each message leaves the queue as its own call
/// starts, so one the user removes, edits or sends alone meanwhile does not go from here too. One that was refused is
/// back at the front with the reason, and `message` stays with the caller.
async fn send_waiting(this: &WeakEntity<Composer>, waiting: Vec<u64>, message: &str, cx: &mut AsyncWindowContext) -> Result<(), String> {
    let (id, queue) = with(this, cx, |this, _, _| (this.id.clone(), this.queue.clone()))?;
    let mut sent = false;
    for waits in waiting {
        let entry = with(this, cx, |this, _, cx| {
            let queue = this.queue.read(cx);
            let editing = queue.editing.as_ref().is_some_and(|(editing, _)| *editing == waits);
            let goes = queue.get(waits).is_some_and(|entry| this.steerable(entry)) && !editing && !this.steering.contains(&waits);
            goes.then(|| {
                this.queue.update(cx, |queue, cx| {
                    cx.notify();
                    queue.take(waits)
                })
            })
            .flatten()
        })?;
        let Some(entry) = entry else { continue };
        if let Err(reason) = steer_into(&id, &entry.text, cx).await {
            restore(&queue, entry, &reason, cx);
            return Err(reason);
        }
        sent = true;
    }
    match to_session(&id, SessionAction::SendNow, message, cx).await {
        // An older Agent CLI has no `send_now`. It took what waited as steering, and takes the draft the same way.
        Err(reason) if reason == UNKNOWN_CONTROL && (sent || !message.trim().is_empty()) => {
            if message.trim().is_empty() {
                Ok(())
            } else {
                steer_into(&id, message, cx).await
            }
        }
        answer => answer,
    }
}

impl Composer {
    fn not_blocked(&self) -> Result<(), String> {
        self.facts.state.blocked.as_ref().map_or(Ok(()), |reason| Err(format!("{reason}. Your draft is still here.")))
    }

    fn goal(&self, message: &str, files: usize) -> Result<Option<goals::Goal>, String> {
        goals::of(self.facts.goals, &self.facts.agent, message, files)
    }

    fn codex_goal(&self, action: String, objective: String, cx: &App) -> Task<Result<String, String>> {
        let id = self.id.clone();
        host::call(move |app| ipc::codex_goal(app, id, action, objective), cx)
    }

    /// Gives the message to the bot it names. None when it names none.
    fn ask_bot(&self, message: &str, files: &[Attachment], cx: &mut App) -> Option<Task<Result<(), String>>> {
        let off = self.facts.agent.iter().any(|argument| argument == "--no-session");
        bots_to_ask(&self.id, off, cx).ask(message, paths_of(files), cx)
    }

    /// Work for a bot leaves this session alone, busy or not; a side question or `/fork` goes to a thread of its own.
    /// None for the rest. While the project is cloned nothing is sent: `start_sending` says why.
    fn leaves(&mut self, message: &str, files: &[Attachment], window: &mut Window, cx: &mut Context<Self>) -> Option<Task<Result<(), String>>> {
        if let Some(asked) = self.ask_bot(message, files, cx) {
            return Some(asked);
        }
        if self.facts.state.blocked.is_some() || is_own(message) {
            return None;
        }
        ground::act(&self.ground.clone(), message, paths_of(files), window, cx)
    }

    fn start_sending(&mut self, message: &str, files: &[Attachment], window: &mut Window, cx: &mut Context<Self>) -> Result<Sent, String> {
        self.not_blocked()?;
        let served = self.facts.state.served;
        if served && message.trim_start().starts_with('!') {
            return Err(SHELL_ELSEWHERE.into());
        }
        if self.facts.state.missing_agent && !is_command(message) {
            return Err("Agent is unavailable. Your draft is still here. Choose an installed agent or open provider settings, then retry.".into());
        }
        if let Some(goal) = self.goal(message, files.len())?.filter(|_| self.facts.goals == Some(goals::Adapter::Codex)) {
            let answer = self.codex_goal(goal.action.id().into(), goal.objective, cx);
            let says = !goal.action.starts();
            return Ok(Sent::Ran(cx.spawn(async move |this, cx| {
                let answer = answer.await?;
                if says {
                    let _ = this.update(cx, |this, cx| this.note(answer, cx));
                }
                Ok(())
            })));
        }
        if served && is_command(message) && files.is_empty() {
            let command = message.to_string();
            // It runs after this handler, and not at all when an earlier /clear refuses it.
            let running = cx.spawn_in(window, async move |this, cx| run_command(&this, command, cx).await);
            return Ok(Sent::Ran(self.fresh.update(cx, |fresh, cx| fresh.track(message, move |_| running, cx))));
        }
        if served {
            self.submitted = Some(Submitted { text: message.into(), files: files.to_vec(), cancelled: None });
        }
        self.clear_offer();
        let (id, text, paths) = (self.id.clone(), message.to_string(), paths_of(files));
        Ok(Sent::Turn(host::call(move |app| ipc::send_prompt(app, id, text, paths), cx), self.turn))
    }

    /// The turn of a message is over: the prompt that may come next is offered, and the prompt counts.
    fn sent(&mut self, reason: String, turn: u64, message: &str, window: &mut Window, cx: &mut Context<Self>) {
        // Only a prompt the user sent counts, and a session that leaves no trace leaves none of it.
        if !self.facts.untraced() {
            record_prompt_sent(window, cx);
        }
        if self.facts.private() || reason != "end_turn" || self.turn != turn {
            return;
        }
        let (id, sent) = (self.id.clone(), message.trim().to_lowercase());
        let offered = host::call(move |app| ipc::prompt_suggestion(app, id), cx);
        cx.spawn_in(window, async move |this, cx| {
            let Some(words) = offered.await.filter(|words| words.trim().to_lowercase() != sent) else { return };
            let _ = this.update_in(cx, |this, window, cx| {
                // The answer may outrun the news that the turn is over; the field shows the words once it rests.
                if this.turn == turn && this.field.read(cx).value(cx).is_empty() {
                    this.offer(words, cx);
                    this.changed(window, cx);
                }
            });
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_token_is_told_from_the_command_alone() {
        assert!(is_token(" /UsageFleet  abc"));
        assert!(!is_token("/usagefleet ") && !is_token("say /usagefleet abc"));
    }

    #[test]
    fn the_pictures_of_a_recalled_message_count_on_from_the_drafts() {
        assert_eq!(renumber("[Image #1] and [Image #2], not [Image #3]", 2, 3), "[Image #4] and [Image #5], not [Image #3]");
        assert_eq!(renumber("[Image #0]", 1, 1), "[Image #0]");
    }

    #[test]
    fn only_three_keys_go_on_after_a_message() {
        assert_eq!([after(None), after(Some(Enter::Now)), after(Some(Enter::Alternate))], [None, None, None]);
        assert_eq!(after(Some(Enter::Next)), Some(After::Next));
    }
}
