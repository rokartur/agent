//! `/clear` in the message field (`fresh-start.tsx`): once the agent confirms it, the next message starts a session
//! with nothing before it and the window goes there. One connection owns the agent's single-use confirmation; only the
//! decision to start fresh is kept with the draft, so a new connection asks for a confirmation again.

use std::future::Future;
use std::time::Duration;

use ade_core::event::Event as Said;
use ade_host::cli_sessions::open_cli_session;
use ade_host::ipc::{self, SessionAction, SessionReply};
use ade_host::thread::{self, DraftFresh};
use gpui_kit::prelude::*;
use gpui_kit::{App, AsyncApp, Context, Entity, EventEmitter, FocusHandle, Pixels, Role, SharedString, Subscription, Task, WeakEntity, Window, canvas, div, px};

use crate::look::{look, text};
use crate::ui::environments::parts::truncated;
use crate::ui::icons::icon;
use crate::ui::kit::button::{Button, Size, Variant};
use crate::ui::kit::popover::{Align, Popover, Side};
use crate::ui::kit::{focus_ring, focus_visible};
use crate::ui::{data, drafts};
use crate::{host, live, query};

const TITLE: &str = "Your next message starts a fresh session";
const DESCRIPTION: &str = "The agent won't see earlier messages in this thread.";
const LEFT: &str = "The conversation changed. Reopen the original draft to continue.";

/// The message being sent: the field shows and keeps it until the host accepted it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Message {
    pub text: String,
    pub paths: Vec<String>,
}

/// What survives a failed send: a confirmation not used yet, and the session one opened.
#[derive(Clone, Default)]
struct Start {
    command: Option<String>,
    destination: Option<(Option<String>, String)>,
}

pub enum Event {
    /// The window goes to this session, and keeps the earlier conversation above it.
    Opened(String),
    /// The field takes the focus again.
    Focus,
    /// Something after the message was sent failed.
    Failed(String),
}

pub struct FreshStart {
    session: String,
    start: Option<Start>,
    held: Option<Message>,
    waiting: bool,
    confirming: bool,
    /// Whether the window can go to another session from here.
    opens: bool,
    /// Grows with each decision, so that a later one ends what an earlier one still waits for.
    revision: u64,
}

impl EventEmitter<Event> for FreshStart {}

/// Whether `event` is the message sent as `message`, by its text and the names of its files.
pub fn matches_fresh_prompt(message: &Message, event: &Said) -> bool {
    let Said::User { text, attachments } = event else { return false };
    if *text != message.text || attachments.len() != message.paths.len() {
        return false;
    }
    message.paths.iter().zip(attachments).enumerate().all(|(index, (path, attachment))| {
        let leaf = path.split(['?', '#']).next().and_then(|path| path.rsplit(['\\', '/']).next()).unwrap_or_default();
        let shown: String = leaf.chars().take(255).collect();
        if matches!(shown.as_str(), "" | "." | "..") || shown.chars().any(char::is_control) {
            let number = index + 1;
            return *attachment == format!("Attachment {number}") || *attachment == format!("Image {number}");
        }
        *attachment == shown
    })
}

/// The one-use command of a reply that asks to confirm `/clear`, and nothing else.
fn confirmation(reply: &SessionReply) -> Option<String> {
    let plain = !reply.started && reply.session.as_deref().is_none_or(str::is_empty) && reply.draft.is_none() && reply.panel.is_none() && reply.document.is_none();
    if reply.defer_clear != Some(true) || !plain {
        return None;
    }
    let confirms = |command: &str| command.strip_prefix("/clear confirm ").is_some_and(|number| !number.is_empty() && number.bytes().all(|byte| byte.is_ascii_digit()));
    reply.choices.iter().find(|choice| choice.label == "Start a fresh conversation" && confirms(&choice.command)).map(|choice| choice.command.clone())
}

/// Hears the first user record of one session.
struct Arrival {
    _hears: Subscription,
}

/// `send_prompt` returns when the whole turn ends. The window goes to the session as soon as its first user record is
/// there, so that questions and approvals can be answered in it.
async fn submit(session: String, message: Message, cx: &mut AsyncApp) -> Result<(), String> {
    let (heard, arrived) = async_channel::bounded::<()>(1);
    let (watched, expected) = (session.clone(), message.clone());
    let arrival = cx.update(|cx| {
        cx.new(|cx| Arrival {
            _hears: live::on_every(cx, move |_, updates, _| {
                if updates.iter().any(|update| update.session == watched && matches_fresh_prompt(&expected, &update.record.event)) {
                    let _ = heard.try_send(());
                }
            }),
        })
    });
    // The host goes on with the turn after this stops waiting for it.
    let mut sent = Box::pin(cx.update(|cx| host::call(move |app| ipc::send_prompt(app, session, message.text, message.paths), cx)));
    let mut arrived = Box::pin(async move { arrived.recv().await });
    let result = std::future::poll_fn(|cx| {
        if let std::task::Poll::Ready(Ok(())) = arrived.as_mut().poll(cx) {
            return std::task::Poll::Ready(Ok(()));
        }
        sent.as_mut().poll(cx).map(|sent| sent.map(drop))
    })
    .await;
    drop(arrival);
    result
}

impl FreshStart {
    /// `initial`: the draft of `session` was left with a fresh start decided.
    pub fn new(session: String, initial: bool, opens: bool) -> FreshStart {
        FreshStart { session, start: initial.then(Start::default), held: None, waiting: false, confirming: false, opens, revision: 0 }
    }

    /// Whether the next message starts a fresh session.
    pub fn armed(&self) -> bool {
        self.start.is_some()
    }

    /// The message on its way, which the field keeps and lets no one edit.
    pub fn held(&self) -> Option<&Message> {
        self.held.as_ref()
    }

    /// Whether nothing else may be sent now.
    pub fn pending(&self) -> bool {
        self.confirming || self.waiting
    }

    fn change(&mut self, start: Option<Start>, cx: &mut Context<FreshStart>) {
        self.start = start;
        self.revision += 1;
        cx.emit(Event::Focus);
        cx.notify();
    }

    /// Takes the reply to `/clear`: true when it was the question whether to start fresh, which the banner answers.
    pub fn arm(&mut self, command: &str, reply: &SessionReply, cx: &mut Context<FreshStart>) -> bool {
        if command.trim() != "/clear" || !self.opens || self.waiting {
            return false;
        }
        let Some(command) = confirmation(reply) else { return false };
        self.change(Some(Start { command: Some(command), destination: None }), cx);
        true
    }

    /// Keeps the current session after all.
    pub fn disarm(&mut self, cx: &mut Context<FreshStart>) {
        self.change(None, cx);
    }

    /// Runs a command of the field. A queued `/clear` leaves the queue before its reply is here, and until then no
    /// second message may follow it into the session it clears.
    pub fn track(&mut self, command: &str, run: impl FnOnce(&mut App) -> Task<Result<(), String>>, cx: &mut Context<FreshStart>) -> Task<Result<(), String>> {
        if command.trim() != "/clear" {
            return run(cx);
        }
        if self.confirming {
            return Task::ready(Err("Wait for the current /clear request to finish.".into()));
        }
        self.confirming = true;
        cx.notify();
        let running = run(cx);
        let (answer, answered) = async_channel::bounded(1);
        // Leaving the caller's task must not leave `/clear` pending for good.
        cx.spawn(async move |this, cx| {
            let result = running.await;
            let _ = this.update(cx, |fresh, cx| {
                fresh.confirming = false;
                cx.notify();
            });
            let _ = answer.try_send(result);
        })
        .detach();
        cx.background_spawn(async move { answered.recv().await.unwrap_or(Ok(())) })
    }

    /// Sends the message as the first of a fresh session. An error means that it was not sent and belongs back in the
    /// field; leaving the conversation meanwhile does not take back a message on its way.
    pub fn send(&mut self, text: String, paths: Vec<String>, cx: &mut Context<FreshStart>) -> Task<Result<(), String>> {
        if self.start.is_none() || self.waiting || !self.opens {
            return Task::ready(Err("Reopen the original conversation before sending.".into()));
        }
        self.waiting = true;
        self.revision += 1;
        let message = Message { text, paths };
        self.held = Some(message.clone());
        cx.notify();
        let sending = Sending { fresh: cx.weak_entity(), revision: self.revision, session: self.session.clone(), message };
        let (answer, answered) = async_channel::bounded(1);
        let cx: &mut App = cx;
        cx.spawn(async move |cx| {
            let opened = sending.open(cx).await;
            let failed = opened.is_err();
            match opened {
                Ok(next) => {
                    sending.accepted(next, cx).await;
                    let _ = answer.try_send(Ok(()));
                }
                Err(error) => drop(answer.try_send(Err(error))),
            }
            if failed {
                // The field takes the message back first: until then a quit still saves the one that is held.
                cx.background_executor().timer(Duration::from_millis(16)).await;
                let _ = sending.update(cx, |fresh, cx| {
                    (fresh.waiting, fresh.held) = (false, None);
                    cx.emit(Event::Focus);
                    cx.notify();
                });
            }
        })
        .detach();
        cx.background_spawn(async move { answered.recv().await.unwrap_or_else(|_| Err(LEFT.into())) })
    }
}

/// One send, which outlives the field it came from.
struct Sending {
    fresh: WeakEntity<FreshStart>,
    revision: u64,
    session: String,
    message: Message,
}

impl Sending {
    /// Updates the field's side, unless it was left or decided anew since.
    fn update<R>(&self, cx: &mut AsyncApp, change: impl FnOnce(&mut FreshStart, &mut Context<FreshStart>) -> R) -> Result<R, String> {
        let updated = self.fresh.update(cx, |fresh, cx| (fresh.revision == self.revision).then(|| change(fresh, cx)));
        updated.ok().flatten().ok_or_else(|| LEFT.into())
    }

    fn start(&self, cx: &mut AsyncApp, change: impl FnOnce(&mut Start)) -> Result<Start, String> {
        self.update(cx, |fresh, _| {
            let start = fresh.start.get_or_insert_default();
            change(start);
            start.clone()
        })
    }

    async fn command(&self, text: String, cx: &mut AsyncApp) -> Result<SessionReply, String> {
        let session = self.session.clone();
        cx.update(|cx| host::call(move |app| ipc::session_action(app, session, SessionAction::Command, text), cx)).await
    }

    /// Asks for a confirmation again, which the next send uses.
    async fn renew(&self, cx: &mut AsyncApp) -> Result<String, String> {
        let command = confirmation(&self.command("/clear".into(), cx).await?);
        let confirmed = self.start(cx, |start| start.command = command)?.command.is_some();
        Err(if confirmed { "Send again to confirm a fresh session. Your message has not been sent." } else { "Cannot verify a fresh session. Reconnect and try /clear again." }.into())
    }

    /// Opens an empty session and sends it the message; the session's id.
    async fn open(&self, cx: &mut AsyncApp) -> Result<String, String> {
        cx.update(drafts::flush).await?;
        let mut start = self.start(cx, |_| ())?;
        if start.destination.is_none() {
            let Some(command) = start.command else { return self.renew(cx).await };
            // A lost answer is ambiguous, so a confirmation is never sent twice.
            self.start(cx, |start| start.command = None)?;
            let reply = self.command(command, cx).await;
            self.start(cx, |_| ())?;
            let reply = match reply {
                Err(error) if error.contains("confirmation expired") => return self.renew(cx).await,
                reply => reply?,
            };
            let Some(session) = reply.session.filter(|session| !session.is_empty()) else {
                return Err("The new session was not confirmed. Your draft is unchanged.".into());
            };
            start = self.start(cx, |start| start.destination = Some((reply.host, session)))?;
        }
        let (at, session) = start.destination.expect("a destination was just confirmed");
        let (at, from) = (at.filter(|at| at != "local"), self.session.clone());
        let next = cx.update(|cx| host::call(move |app| async move { open_cli_session(app.state(), app.state(), at, session, Some(from)).await }, cx)).await?;
        self.start(cx, |_| ())?;
        if next == self.session {
            return Err("The session did not change. Your message has not been sent.".into());
        }
        let warmed = next.clone();
        cx.update(|cx| host::call(move |app| ipc::warm_session(app, warmed), cx)).await?;
        self.start(cx, |_| ())?;
        let read = next.clone();
        let target = cx.update(|cx| host::blocking(move |app| thread::session_records(app.state(), app.state(), read), cx)).await?;
        self.start(cx, |_| ())?;
        let used = target.records.iter().any(|record| matches!(record.event, Said::User { .. }));
        if target.previous_session.as_deref() != Some(&self.session) || !target.served || target.command.iter().any(|part| part == "--no-session") || target.working || used {
            return Err("Could not verify an empty new session. Your draft is unchanged.".into());
        }
        submit(next.clone(), self.message.clone(), cx).await?;
        Ok(next)
    }

    /// The host has the message: nothing that fails from here on may put it back in the old field or send it again.
    async fn accepted(&self, next: String, cx: &mut AsyncApp) {
        let here = self.update(cx, |fresh, cx| {
            (fresh.start, fresh.held, fresh.waiting) = (None, None, false);
            cx.notify();
        });
        let saved = match here {
            Ok(()) => cx.update(drafts::flush).await,
            // The field is gone: its saved draft goes only while it still is this message.
            Err(_) => {
                let (session, Message { text, paths }) = (self.session.clone(), self.message.clone());
                let fresh = DraftFresh { previous: true, value: false };
                cx.update(|cx| host::blocking(move |app| thread::save_draft(app, session, String::new(), Some(Vec::new()), Some(text), Some(paths), Some(fresh)), cx)).await
            }
        };
        cx.update(|cx| {
            for key in [data::SIDEBAR, data::SESSIONS, data::ACTIVITY, "cli-sessions"] {
                query::invalidate(key, cx);
            }
        });
        let _ = self.update(cx, |_, cx| {
            if let Err(error) = saved {
                cx.emit(Event::Failed(error));
            }
            cx.emit(Event::Opened(next));
        });
    }
}

/// What the notice's line has room for: whether the title and the description each need their button.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Room {
    title: bool,
    description: bool,
    /// Too narrow for the description, which only its button shows.
    narrow: bool,
}

/// `outer`: the notice's width; `title` and `description`: their widths in full.
fn room(outer: f32, title: f32, description: f32) -> Room {
    // Between the borders and the padding, then without the eraser, the close button and the gaps beside them.
    let inside = outer - 8.;
    let line = inside - 24. - 48. - 8.;
    let narrow = inside <= 400.;
    let title_room = if narrow { line - 28. } else { line - 4. };
    Room { title: title > title_room + 0.01, description: narrow || description > line - title - 4. + 0.01, narrow }
}

/// What tells the rest of a cut line: a sign without a ground, under the pointer in the text's own color.
#[derive(IntoElement)]
struct Info {
    focus: FocusHandle,
    label: SharedString,
}

impl RenderOnce for Info {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let ring = focus_visible(&self.focus, window).then(|| focus_ring(px(6.), 0., 1., cx));
        let look = look(cx);
        let foreground = look.foreground;
        gpui_kit::base::Button::new("details")
            .track_focus(&self.focus)
            .accessibility_label(self.label)
            .relative()
            .flex()
            .flex_none()
            .size(px(24.))
            .items_center()
            .justify_center()
            .rounded(px(6.))
            .cursor_pointer()
            .text_color(look.text_secondary)
            .hover(move |button| button.text_color(foreground))
            .child(icon("info", 14.))
            .children(ring)
    }
}

/// The notice over the message field, which overlaps its top edge; None while the next message goes to this session.
pub fn banner(fresh: &Entity<FreshStart>, window: &mut Window, cx: &mut App) -> Option<impl IntoElement + use<>> {
    if !fresh.read(cx).armed() {
        return None;
    }
    let held = fresh.read(cx).held.is_some();
    let width = window.use_keyed_state("fresh-start-width", cx, |_, _| None::<Pixels>);
    let wide = |words: &'static str, weight: u16, window: &Window| {
        let mut style = window.text_style();
        style.font_weight = gpui_kit::FontWeight(f32::from(weight));
        f32::from(window.text_system().shape_line(words.into(), px(12.), &[style.to_run(words.len())], None).width())
    };
    let room = room(width.read(cx).map_or(f32::MAX, f32::from), wide(TITLE, 500, window), wide(DESCRIPTION, 400, window));
    let look = look(cx);
    let (secondary, foreground) = (look.text_secondary, look.foreground);
    let details = |id: &'static str, label: String, words: &'static str| {
        Popover::new(id)
            .side(Side::Top)
            .align(Align::End)
            .hovers()
            .name("Notice details")
            .max_w(px(480.))
            .text_size(px(12.))
            .trigger(move |trigger| Info { focus: trigger.focus.clone(), label: label.into() })
            .content(move |_, _, _| div().line_height(px(16.)).child(words))
    };
    let measured = canvas(
        move |bounds, _, cx| {
            if *width.read(cx) != Some(bounds.size.width) {
                width.update(cx, |width, cx| {
                    *width = Some(bounds.size.width);
                    cx.notify();
                });
            }
        },
        |_, (), _, _| (),
    );
    let line = div()
        .id("notice")
        .role(Role::Status)
        .aria_label(SharedString::from(format!("{TITLE} {DESCRIPTION}")))
        .flex()
        .flex_1()
        .min_w_0()
        .items_center()
        .gap(px(4.))
        .child(text(truncated(TITLE), 500, 12., 24.).text_color(foreground))
        .children(room.title.then(|| details("title-details", format!("Show full title: {TITLE}"), TITLE)))
        .children((!room.narrow).then(|| text(truncated(DESCRIPTION), 400, 12., 16.).flex_1().text_color(secondary)))
        .children(room.description.then(|| details("description-details", format!("Show details: {TITLE}"), DESCRIPTION)));
    let keep = fresh.downgrade();
    let close = Button::new("keep")
        .variant(Variant::Ghost)
        .size_of(Size::Sm)
        .icon("x", 14.)
        .name("Keep the current session")
        .tooltip("Keep the current session")
        .disabled(held)
        .w(px(24.))
        .h(px(28.))
        .min_h_0()
        .p_0()
        .rounded(px(12.))
        .on_click(move |_, _, cx| drop(keep.update(cx, |fresh, cx| fresh.disarm(cx))));
    Some(
        div()
            .relative()
            .mx(px(22.))
            .mb(px(-25.))
            .flex()
            .flex_none()
            .items_center()
            .gap(px(4.))
            .rounded_t(px(16.))
            .border_1()
            .border_b_0()
            .border_color(look.composer_outline)
            .bg(look.surface_raised)
            .px(px(3.))
            .pt(px(4.))
            .pb(px(22.))
            .child(measured.absolute().top_0().left(px(-1.)).right(px(-1.)).h_0())
            .child(div().flex().size(px(24.)).flex_none().items_center().justify_center().child(icon("eraser", 12.).text_color(secondary)))
            .child(line)
            .child(div().flex().w(px(48.)).flex_none().justify_end().child(close)),
    )
}

#[cfg(test)]
#[path = "fresh_start_tests.rs"]
mod tests;
