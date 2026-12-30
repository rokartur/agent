//! What the user has answered of a question so far (`question-drafts.ts`, `question-uploads.tsx`), one entity for every
//! view that asks it, in memory only. A request's id is an agent's own, so a form that changed starts over.

use std::collections::BTreeMap;
use std::sync::Arc;

use ade_core::event::Event;
use ade_host::ipc::question_file::{Action, question_file};
use gpui_kit::{App, AppContext as _, AsyncApp, Context, Entity, Global, SharedString, Subscription, Task};
use serde_json::{Value, json};

use super::attachments::{Sized, Source};
use super::question::{Draft, UNCONFIRMED_FILES};
use super::question_files::{self as files, Policy};
use crate::host;
use crate::live::{self, LiveEvent};

#[derive(Clone, Debug, PartialEq)]
pub enum State {
    Uploading(u8),
    Done,
    Failed(&'static str),
}

/// A file of the answer to the question at `question`.
#[derive(Clone, Debug, PartialEq)]
pub struct File {
    pub id: u64,
    pub question: usize,
    pub sized: Sized,
    pub source: Source,
    pub state: State,
    /// The agent's name for its copy, for as long as this connection lasts.
    ticket: Option<String>,
}

pub struct Answers {
    owner: String,
    request: Value,
    signature: String,
    policy: Option<Policy>,
    pub index: usize,
    /// Without those of secret questions, which stay in the form they were typed in.
    pub drafts: BTreeMap<String, Draft>,
    /// The first secret question that was answered: a new form starts from it, since what was typed went with the old one.
    pub retype: Option<usize>,
    pub collapsed: bool,
    pub files: Vec<File>,
    pub notice: Option<SharedString>,
    serial: u64,
    /// Held by the upload under way: they go one at a time.
    turn: Arc<async_lock::Mutex<()>>,
    _live: Subscription,
}

#[derive(Default)]
struct Shared(BTreeMap<(String, String), Entity<Answers>>);

impl Global for Shared {}

/// The answers to `request` of session `owner`, begun or as they were left.
pub fn answers(owner: &str, request: &Value, message: &str, schema: &Value, cx: &mut App) -> Entity<Answers> {
    let key = (owner.to_string(), request.to_string());
    let signature = json!([message, schema]).to_string();
    if let Some(answers) = cx.default_global::<Shared>().0.get(&key).cloned()
        && answers.read(cx).signature == signature
    {
        return answers;
    }
    let live = live::session(owner, cx);
    let answers = cx.new(|cx| Answers {
        owner: owner.into(),
        request: request.clone(),
        signature,
        policy: files::policy(schema).filter(|_| request.as_str().is_some_and(|request| !request.is_empty())),
        index: 0,
        drafts: BTreeMap::new(),
        retype: None,
        collapsed: false,
        files: Vec::new(),
        notice: None,
        serial: 0,
        turn: Arc::default(),
        _live: cx.subscribe(&live, |this: &mut Answers, live, event, cx| {
            if let LiveEvent::Appended(range) = event {
                let events: Vec<Event> = live.read(cx).records()[range.clone()].iter().map(|record| record.event.clone()).collect();
                events.iter().for_each(|event| this.heard(event, cx));
            }
        }),
    });
    cx.global_mut::<Shared>().0.insert(key, answers.clone());
    answers
}

impl Answers {
    fn heard(&mut self, event: &Event, cx: &mut Context<Answers>) {
        match event {
            Event::Link { up: false } => self.interrupt(cx),
            Event::Replay | Event::TurnEnd { .. } | Event::TurnStart => self.forget(cx),
            Event::Answered { request, .. } if *request == self.request => self.forget(cx),
            _ => {}
        }
    }

    /// The question is answered or gone: nothing of it is kept.
    pub fn forget(&mut self, cx: &mut Context<Answers>) {
        let key = (self.owner.clone(), self.request.to_string());
        let this = cx.entity_id();
        cx.defer(move |cx| {
            let shared = &mut cx.global_mut::<Shared>().0;
            if shared.get(&key).is_some_and(|answers| answers.entity_id() == this) {
                shared.remove(&key);
            }
        });
    }

    /// Tickets live as long as the connection. The files stay, to be sent again when the user asks.
    fn interrupt(&mut self, cx: &mut Context<Answers>) {
        for file in self.files.iter_mut().filter(|file| !matches!(file.state, State::Failed(_))) {
            (file.state, file.ticket) = (State::Failed(files::LOST), None);
        }
        cx.notify();
    }

    pub fn takes_files(&self) -> bool {
        self.policy.is_some()
    }

    pub fn files_of(&self, question: usize) -> impl Iterator<Item = &File> {
        self.files.iter().filter(move |file| file.question == question)
    }

    /// The question of the first file that is not with the agent yet.
    pub fn unfinished(&self) -> Option<usize> {
        self.files.iter().find(|file| file.state != State::Done).map(|file| file.question)
    }

    pub fn add(&mut self, question: usize, added: Vec<(Sized, Source)>, cx: &mut Context<Answers>) {
        let Some(policy) = self.policy else {
            self.notice = Some(files::UNAVAILABLE.into());
            return cx.notify();
        };
        self.notice = None;
        for (sized, source) in added {
            let others: Vec<Sized> = self.files.iter().map(|file| file.sized.clone()).collect();
            if let Some(problem) = files::problem(&sized, &others, policy) {
                self.notice.get_or_insert(problem.into());
                continue;
            }
            self.serial += 1;
            self.files.push(File { id: self.serial, question, sized, source, state: State::Uploading(0), ticket: None });
            self.upload(self.serial, cx);
        }
        cx.notify();
    }

    pub fn remove(&mut self, id: u64, cx: &mut Context<Answers>) {
        self.notice = None;
        if let Some(at) = self.files.iter().position(|file| file.id == id) {
            let file = self.files.remove(at);
            // The agent's copy of one still on its way goes once its last chunk is there.
            if let Some(ticket) = file.ticket.filter(|_| file.state == State::Done) {
                self.drop_ticket(ticket, cx).detach();
            }
        }
        cx.notify();
    }

    pub fn retry(&mut self, id: u64, cx: &mut Context<Answers>) {
        self.notice = None;
        self.serial += 1;
        let next = self.serial;
        if let Some(file) = self.files.iter_mut().find(|file| file.id == id) {
            (file.id, file.state) = (next, State::Uploading(0));
            if let Some(ticket) = file.ticket.take() {
                self.drop_ticket(ticket, cx).detach();
            }
            self.upload(next, cx);
        }
        cx.notify();
    }

    fn command(&self, action: Action, cx: &App) -> Task<Result<Value, String>> {
        let (owner, request) = (self.owner.clone(), self.request.as_str().unwrap_or_default().to_string());
        host::call(move |app| async move { question_file(app.state(), owner, request, action).await }, cx)
    }

    fn drop_ticket(&self, ticket: String, cx: &mut Context<Answers>) -> Task<()> {
        let removing = self.command(Action::Remove { ticket }, cx);
        cx.spawn(async move |this, cx| {
            if !removing.await.is_ok_and(|reply| reply["removed"] == true) {
                let _ = this.update(cx, |this, cx| {
                    this.notice = Some(files::NOT_REMOVED.into());
                    cx.notify();
                });
            }
        })
    }

    fn file(&mut self, id: u64) -> Option<&mut File> {
        self.files.iter_mut().find(|file| file.id == id && matches!(file.state, State::Uploading(_)))
    }

    fn upload(&mut self, id: u64, cx: &mut Context<Answers>) {
        let (turn, private) = (self.turn.clone(), self.policy.is_some_and(|policy| policy.private));
        cx.spawn(async move |this, cx: &mut AsyncApp| {
            let _turn = turn.lock().await;
            let Ok(Some((sized, source))) = this.update(cx, |this, _| this.file(id).map(|file| (file.sized.clone(), file.source.clone()))) else { return };
            let bytes = cx.background_spawn(async move { source.read() }).await;
            let mut accepted = None;
            let done = match bytes {
                Ok(bytes) if !private || files::is_image(&sized) || files::is_text(&bytes) => {
                    let (sender, asker) = (cx.clone(), this.clone());
                    let mut progress = cx.clone();
                    let send = |action| {
                        let command = asker.read_with(&sender, |this, cx| this.command(action, cx));
                        async move { command.map_err(|error| error.to_string())?.await }
                    };
                    files::upload(&sized, &bytes, send, |ticket, percent| {
                        accepted = Some(ticket.to_string());
                        let wanted = this.update(&mut progress, |this, cx| {
                            let file = this.file(id)?;
                            (file.ticket, file.state) = (Some(ticket.into()), State::Uploading(percent));
                            cx.notify();
                            Some(())
                        });
                        matches!(wanted, Ok(Some(())))
                    })
                    .await
                    .map_err(|_| files::INTERRUPTED)
                }
                Ok(_) => Err(files::UNSUPPORTED),
                // An agent's error may hold a private path or a part of the answer, so none is shown.
                Err(_) => Err(files::INTERRUPTED),
            };
            let _ = this.update(cx, |this, cx| {
                cx.notify();
                match (this.file(id), done) {
                    (Some(file), Ok(_)) => return file.state = State::Done,
                    (Some(file), Err(problem)) => (file.state, file.ticket) = (State::Failed(problem), None),
                    (None, _) => {}
                }
                if let Some(ticket) = accepted {
                    this.drop_ticket(ticket, cx).detach();
                }
            });
        })
        .detach();
    }

    /// Sends the accepted `result` with its files. Only a plain yes of the agent ends the form.
    pub fn submit(&self, result: Value, cx: &App) -> Task<Result<(), String>> {
        let tickets: Option<Vec<Value>> =
            self.files.iter().map(|file| file.ticket.as_ref().filter(|_| file.state == State::Done).map(|ticket| json!({ "question": file.question, "ticket": ticket }))).collect();
        let Some(attachments) = tickets else { return Task::ready(Err(files::INTERRUPTED.into())) };
        let action = serde_json::from_value(json!({ "operation": "answer", "result": result, "attachments": attachments })).expect("an answer reads back");
        let sending = self.command(action, cx);
        cx.background_spawn(async move {
            // A lost acknowledgement must not become a second answer.
            if sending.await.is_ok_and(|reply| reply["answered"] == true) { Ok(()) } else { Err(UNCONFIRMED_FILES.into()) }
        })
    }
}
