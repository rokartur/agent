//! A change to a computer, from its confirmation to its end (`environment-job.tsx`). The host words what the action does
//! and gives a ticket; nothing runs before the user confirms that text. While it runs, the dialog shows its output and
//! the questions `ssh` asks: an unknown host key to confirm, a password, a one-time code. An answer goes to the host
//! once and is kept nowhere here.

use std::rc::Rc;
use std::time::Duration;

use ade_host::environments::{self as host_side, Action, JobEvent, Plan};
use gpui_kit::component::input::InputEvent;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, ClipboardItem, Context, Entity, EventEmitter, Role, ScrollHandle, SharedString, Subscription, Window, div, px};

use super::model::{JobState, OpenPrompt, fold_job, merge_job_events};
use super::parts::{code, footer, framed, note, problem, sm, small, status, wide, words, xs};
use crate::host;
use crate::i18n::tr;
use crate::look::{look, mono_family, radius, text};
use crate::ui::kit::button::{Button, Variant};
use crate::ui::kit::dialog::{Dialog, Handle, Header, body};
use crate::ui::kit::input::{Input, InputContentType, InputState};

type Changed = Rc<dyn Fn(&mut Window, &mut App)>;

/// Starts host actions and shows their dialogs. `changed` runs when a job's dialog closes, so the page reads the host
/// again.
pub struct HostAction {
    pub busy: bool,
    pub error: SharedString,
    changed: Changed,
}

impl HostAction {
    pub fn new(changed: impl Fn(&mut Window, &mut App) + 'static) -> HostAction {
        HostAction { busy: false, error: SharedString::default(), changed: Rc::new(changed) }
    }

    pub fn start(&mut self, action: Action, window: &mut Window, cx: &mut Context<HostAction>) {
        self.busy = true;
        cx.notify();
        let planned = host::blocking(move |app| host_side::environment_plan(app.state(), app.state(), action), cx);
        cx.spawn_in(window, async move |this, cx| {
            let planned = planned.await;
            let _ = this.update_in(cx, |this, window, cx| match planned {
                Ok(plan) if plan.confirm => {
                    (this.busy, this.error) = (false, SharedString::default());
                    cx.notify();
                    ask(plan, cx.entity(), window, cx);
                }
                Ok(plan) => this.run(plan, window, cx),
                Err(error) => this.failed(error, cx),
            });
        })
        .detach();
    }

    fn failed(&mut self, error: String, cx: &mut Context<HostAction>) {
        (self.busy, self.error) = (false, error.into());
        cx.notify();
    }

    fn run(&mut self, plan: Plan, window: &mut Window, cx: &mut Context<HostAction>) {
        (self.busy, self.error) = (true, SharedString::default());
        cx.notify();
        let ticket = plan.ticket;
        let started = host::blocking(move |app| host_side::environment_run(app.clone(), app.state(), app.state(), ticket), cx);
        cx.spawn_in(window, async move |this, cx| {
            let started = started.await;
            let _ = this.update_in(cx, |this, window, cx| match started {
                Ok(job) => {
                    let action = cx.entity();
                    let closed = move |window: &mut Window, cx: &mut App| {
                        let changed = action.update(cx, |action, cx| {
                            action.busy = false;
                            cx.notify();
                            action.changed.clone()
                        });
                        changed(window, cx);
                    };
                    show_job(job, plan.title, closed, window, cx);
                }
                Err(error) => this.failed(error, cx),
            });
        })
        .detach();
    }
}

/// What continuing does, before anything has changed.
fn ask(plan: Plan, action: Entity<HostAction>, window: &mut Window, cx: &mut App) {
    let title = plan.title.clone();
    let content = move |dialog: &Handle, _: &mut Window, _: &mut App| {
        let steps = plan.effects.iter().enumerate().map(|(index, effect)| {
            let number = div().flex_none().w(px(20.)).text_right().child(format!("{}.\u{a0}", index + 1));
            div().id(("effect", index)).role(Role::ListItem).flex().child(number).child(div().flex_1().min_w_0().child(effect.clone()))
        });
        let (cancel, run, action, plan_run) = (dialog.clone(), dialog.clone(), action.clone(), plan.clone());
        let (variant, label) = if plan.danger { (Variant::Danger, "Stop accepting") } else { (Variant::Primary, "Continue") };
        div()
            .child(Header::new(dialog).title(plan.title.clone()).description("Nothing has changed yet. This is what continuing does:"))
            .child(
                body().child(div().id("effects").role(Role::List).aria_label("What this does").flex().flex_col().gap(px(8.)).children(steps)).child(
                    footer()
                        .mt(px(16.))
                        .child(Button::new("cancel").variant(Variant::Ghost).label("Cancel").on_click(move |_, window, cx| cancel.close(window, cx)))
                        .child(Button::new("confirm").variant(variant).label(label).on_click(move |_, window, cx| {
                            run.close(window, cx);
                            action.update(cx, |action, cx| action.run(plan_run.clone(), window, cx));
                        })),
                ),
            )
    };
    wide(Dialog::new(content), 34., window).name(title).open(window, cx);
}

/// A job's events as they add up: what it already wrote, then what it writes, each once.
pub struct Follow {
    job: String,
    events: Vec<JobEvent>,
    pub state: JobState,
    _hears: Subscription,
}

impl Follow {
    pub fn new(job: String, cx: &mut Context<Follow>) -> Follow {
        let hears = host::on("environment-job", cx, |this: &mut Follow, event: JobEvent, cx| {
            if event.job == this.job {
                this.add(vec![event], cx);
            }
        });
        let id = job.clone();
        let wrote = host::blocking(move |app| host_side::environment_job_events(app.state(), id, 0), cx);
        cx.spawn(async move |this, cx| {
            if let Ok(events) = wrote.await {
                let _ = this.update(cx, |this, cx| this.add(events, cx));
            }
        })
        .detach();
        Follow { job, events: Vec::new(), state: JobState::default(), _hears: hears }
    }

    fn add(&mut self, more: Vec<JobEvent>, cx: &mut Context<Follow>) {
        merge_job_events(&mut self.events, more);
        self.state = fold_job(&self.events);
        cx.notify();
    }
}

/// The dialog of a running job. It stays until the job ends: its questions are answered there.
pub fn show_job(job: String, title: String, closed: impl Fn(&mut Window, &mut App) + 'static, window: &mut Window, cx: &mut App) {
    let follow = cx.new(|cx| Follow::new(job.clone(), cx));
    let view = cx.new(|cx| JobView::new(job, title.clone().into(), follow.clone(), window, cx));
    let content = move |dialog: &Handle, window: &mut Window, cx: &mut App| view.update(cx, |view, cx| view.content(dialog, window, cx));
    wide(Dialog::new(content), 40., window)
        .name(title)
        .on_ask(move |_, _, cx| follow.read(cx).state.end.is_some())
        .on_close(closed)
        .open(window, cx);
}

struct JobView {
    job: String,
    title: SharedString,
    follow: Entity<Follow>,
    form: Option<(Entity<PromptForm>, Subscription)>,
    error: SharedString,
    scroll: ScrollHandle,
    lines: usize,
    _changes: Subscription,
}

impl JobView {
    fn new(job: String, title: SharedString, follow: Entity<Follow>, window: &mut Window, cx: &mut Context<JobView>) -> JobView {
        let changes = cx.observe_in(&follow, window, |this, _, window, cx| this.changed(window, cx));
        JobView { job, title, follow, form: None, error: SharedString::default(), scroll: ScrollHandle::new(), lines: 0, _changes: changes }
    }

    fn changed(&mut self, window: &mut Window, cx: &mut Context<JobView>) {
        let state = &self.follow.read(cx).state;
        let (lines, prompt) = (state.lines.len(), state.prompts.first().cloned());
        if std::mem::replace(&mut self.lines, lines) != lines {
            self.scroll.scroll_to_bottom();
        }
        if self.form.as_ref().map(|(form, _)| &form.read(cx).prompt) != prompt.as_ref() {
            self.form = prompt.map(|prompt| {
                let form = cx.new(|cx| PromptForm::new(self.job.clone(), prompt, window, cx));
                let answers = cx.subscribe(&form, |this, _, Answered(error), cx| {
                    this.error = error.clone();
                    cx.notify();
                });
                (form, answers)
            });
        }
        cx.notify();
    }

    fn cancel(&mut self, cx: &mut Context<JobView>) {
        let job = self.job.clone();
        let canceled = host::blocking(move |app| host_side::environment_job_cancel(app.state(), job), cx);
        cx.spawn(async move |this, cx| {
            if let Err(error) = canceled.await {
                let _ = this.update(cx, |this, cx| {
                    this.error = error.into();
                    cx.notify();
                });
            }
        })
        .detach();
    }

    fn content(&mut self, dialog: &Handle, window: &mut Window, cx: &mut Context<JobView>) -> AnyElement {
        let state = self.follow.read(cx).state.clone();
        let (secondary, tokens) = (look(cx).text_secondary, look(cx));
        let log = framed(cx)
            .id("log")
            .role(Role::Log)
            .aria_label("Output")
            .focusable()
            .tab_index(0)
            .max_h(window.viewport_size().height * 0.4)
            .min_h(px(64.))
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .bg(tokens.surface_muted)
            .p(px(8.));
        let log = text(log, 400, 12., 16.)
            .font_family(mono_family(cx))
            .when(state.lines.is_empty() && state.end.is_none(), |log| log.child(div().text_color(secondary).child("Starting…")))
            .children(state.lines.iter().map(|line| {
                let said = if line.text.is_empty() { " ".into() } else { line.text.clone() };
                div().when(line.error, |row| row.text_color(secondary)).child(words(("line", line.seq), said, cx))
            }));
        let done = state.end.clone().map(|(ok, message)| if ok { status("end", sm()).child(words("message", message, cx)) } else { problem("end", message, cx) });
        let offline = state.end.as_ref().filter(|(ok, _)| !ok).and_then(|(_, message)| OfflineCommand::of(message));
        let last = if state.end.is_some() {
            let dialog = dialog.clone();
            Button::new("done").label("Done").on_click(move |_, window, cx| dialog.close(window, cx))
        } else {
            Button::new("cancel").variant(Variant::Ghost).label("Cancel").on_click(cx.listener(|this, _, _, cx| this.cancel(cx)))
        };
        let form = self.form.as_ref().map(|(form, _)| form.clone());
        let runs = (state.end.is_none() && form.is_none()).then(|| status("running", note("Running…", cx)));
        div()
            .child(Header::new(dialog).title(self.title.clone()))
            .child(
                body().child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(12.))
                        .child(log)
                        .children(form)
                        .children((!self.error.is_empty()).then(|| problem("problem", self.error.clone(), cx)))
                        .children(done)
                        .children(runs)
                        .children(offline)
                        .child(footer().child(last)),
                ),
            )
            .into_any_element()
    }
}

/// The host took an answer, or did not and says why.
pub struct Answered(pub SharedString);

impl EventEmitter<Answered> for PromptForm {}

/// One question of `ssh`, to answer or to decline.
pub struct PromptForm {
    job: String,
    pub prompt: OpenPrompt,
    typed: Entity<InputState>,
    sending: bool,
    _enter: Subscription,
}

impl PromptForm {
    pub fn new(job: String, prompt: OpenPrompt, window: &mut Window, cx: &mut Context<PromptForm>) -> PromptForm {
        let typed = cx.new(|cx| InputState::new(window, cx).masked(true));
        let enter = cx.subscribe_in(&typed, window, |this, typed, event, window, cx| match event {
            InputEvent::PressEnter { .. } if !typed.read(cx).value().is_empty() => this.send_typed(window, cx),
            InputEvent::Change => cx.notify(),
            _ => {}
        });
        if prompt.secret && !prompt.confirm {
            typed.update(cx, |typed, cx| typed.focus(window, cx));
        }
        PromptForm { job, prompt, typed, sending: false, _enter: enter }
    }

    /// The typed secret leaves this view with the call and is cleared whether or not `ssh` took it.
    fn send_typed(&mut self, window: &mut Window, cx: &mut Context<PromptForm>) {
        let secret = self.typed.read(cx).value().to_string();
        self.send(Some(secret), window, cx);
    }

    fn send(&mut self, answer: Option<String>, window: &mut Window, cx: &mut Context<PromptForm>) {
        if std::mem::replace(&mut self.sending, true) {
            return;
        }
        self.typed.update(cx, |typed, cx| typed.set_value("", window, cx));
        cx.notify();
        let (job, prompt) = (self.job.clone(), self.prompt.prompt.clone());
        let sent = host::call(move |app| host_side::environment_job_answer(app, job, prompt, answer), cx);
        cx.spawn(async move |this, cx| {
            let sent = sent.await;
            let _ = this.update(cx, |this, cx| {
                this.sending = false;
                cx.emit(Answered(sent.err().unwrap_or_default().into()));
                cx.notify();
            });
        })
        .detach();
    }
}

impl Render for PromptForm {
    fn render(&mut self, _: &mut Window, cx: &mut Context<PromptForm>) -> impl IntoElement {
        let answer = |id: &'static str, label: &'static str, variant, answer: Option<&'static str>, cx: &mut Context<PromptForm>| {
            Button::new(id)
                .variant(variant)
                .label(label)
                .disabled(self.sending)
                .on_click(cx.listener(move |this, _, window, cx| this.send(answer.map(String::from), window, cx)))
        };
        let frame = |name: &'static str, cx: &App| framed(cx).id("prompt").data("prompt", &self.prompt.prompt).role(Role::Region).aria_label(name).flex().flex_col().gap(px(8.)).p(px(12.));
        let asked = |cx: &App| xs().data("class", "ssh-asks").font_family(mono_family(cx)).child(words("text", self.prompt.text.clone(), cx));
        if self.prompt.confirm {
            let compare = "Compare the fingerprint with the host's own before you trust it. Declining ends the action and runs nothing on the host.";
            return frame("Question from ssh", cx)
                .child(text(div(), 500, 14., 20.).child("ssh asks before it continues"))
                .child(asked(cx))
                .child(note(compare, cx))
                .child(footer().child(answer("decline", "Decline", Variant::Ghost, None, cx)).child(answer("trust", "Trust this host", Variant::Secondary, Some("yes"), cx)));
        }
        if !self.prompt.secret {
            return frame("Message from ssh", cx).child(asked(cx)).child(footer().child(answer("ok", "OK", Variant::Secondary, Some(""), cx)));
        }
        let label = if self.prompt.text.is_empty() { "ssh asks for a secret".into() } else { self.prompt.text.clone() };
        let send = Button::new("send")
            .variant(Variant::Secondary)
            .label("Send")
            .disabled(self.sending || self.typed.read(cx).value().is_empty())
            .on_click(cx.listener(|this, _, window, cx| this.send_typed(window, cx)));
        frame("Question from ssh", cx)
            .child(Input::new(&self.typed, label).content(InputContentType::Password).labelled().description("Sent to ssh once. Agent does not save or log it."))
            .child(footer().child(answer("decline", "Decline", Variant::Ghost, None, cx)).child(send))
    }
}

/// The command a refused update names for a terminal on that computer, ready to copy.
#[derive(IntoElement)]
pub struct OfflineCommand(SharedString);

impl OfflineCommand {
    /// None for any other message.
    pub fn of(message: &str) -> Option<OfflineCommand> {
        let command = message.split_once("run in a terminal: ")?.1;
        let host = command.strip_prefix("agent update ")?.split_once(" --yes")?.0;
        (!host.is_empty() && !host.contains(char::is_whitespace)).then(|| OfflineCommand(format!("agent update {host} --yes").into()))
    }
}

impl RenderOnce for OfflineCommand {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let copied = window.use_keyed_state("offline-command", cx, |_, _| false);
        let label = tr(if *copied.read(cx) { "Copied" } else { "Copy command" }, cx);
        let command = self.0.clone();
        let copy = small("copy", Variant::Secondary, label).on_click(move |_, _, cx| {
            cx.write_to_clipboard(ClipboardItem::new_string(command.to_string()));
            copied.update(cx, |copied, cx| {
                *copied = true;
                cx.notify();
                cx.spawn(async move |copied, cx| {
                    cx.background_executor().timer(Duration::from_secs(2)).await;
                    let _ = copied.update(cx, |copied, cx| {
                        *copied = false;
                        cx.notify();
                    });
                })
                .detach();
            });
        });
        let line = code("command", self.0, cx).flex_1().truncate().rounded(radius::MD).bg(look(cx).surface_muted).px(px(8.)).py(px(4.));
        div().flex().items_center().gap(px(8.)).child(line).child(copy)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_refused_update_names_its_command() {
        let of = |message: &str| OfflineCommand::of(message).map(|command| command.0.to_string());
        assert_eq!(of("Agent could not be updated: run in a terminal: agent update studio --yes, then check again.").as_deref(), Some("agent update studio --yes"));
        assert_eq!(of("The connection was refused."), None);
        assert_eq!(of("run in a terminal: agent update a b --yes"), None);
    }
}
