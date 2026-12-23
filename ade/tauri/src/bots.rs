//! The bots of the window: lasting profiles whose sessions, jobs, memories and approvals are ade-core's
//! (`ade_core::bots`, one file under the app's data). This module gives them hands: `engine` starts and follows the
//! jobs in ordinary sessions, `tools` is what a bot may do through its MCP server (`mcp`) and what the user's buttons
//! do on its behalf, with the same rights, confirmations and history for both, `importer` reads what came out of Grok
//! Bot and `computer` is the browser and the device a bot has to itself.
//!
//! A bot's session is an ordinary session with `SessionMeta::bot` set. It must run an ACP agent on this computer: only
//! that one takes the bots' MCP server.

mod computer;
mod engine;
mod importer;
pub mod mcp;
mod tools;

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Condvar, Mutex};

use ade_core::bots::plan::{Import, Item};
use ade_core::bots::routines::Routine;
use ade_core::bots::{self as core, Action, Approval, Bot, BotState, Job, Memory, Message, Room, Version};
use ade_core::log::redact;
use ade_core::store::{SessionMeta, Store, now_ms};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tauri::{AppHandle, Emitter as _, Manager as _};

use crate::ipc::{self, Sessions};

/// Sent to every window when something about the bots changed; its payload is the revision.
pub const EVENT: &str = "bots";

/// The app's managed state for this module.
pub struct Bots {
    root: PathBuf,
    revision: AtomicU64,
    /// The sessions the bridges speak for, by token.
    tokens: Mutex<HashMap<String, String>>,
    /// The jobs whose prompt is on its way to an agent.
    sending: Mutex<HashSet<String>>,
    /// Looks in a row at which a job read as working while nothing ran.
    idle: Mutex<HashMap<String, u32>>,
    /// One look at a time, so two of them never start the same job.
    gate: Mutex<()>,
    /// Imports change here only, one at a time: a reading that ends must not undo a pause.
    imports: Mutex<()>,
    reading: Mutex<HashSet<String>>,
    poked: Mutex<bool>,
    wake: Condvar,
}

impl Bots {
    pub fn open(root: &Path) -> Bots {
        Bots {
            root: root.to_path_buf(),
            revision: AtomicU64::new(1),
            tokens: Mutex::default(),
            sending: Mutex::default(),
            idle: Mutex::default(),
            gate: Mutex::default(),
            imports: Mutex::default(),
            reading: Mutex::default(),
            poked: Mutex::new(false),
            wake: Condvar::new(),
        }
    }

    fn load(&self) -> Result<core::Bots, String> {
        core::load(&self.root)
    }

    /// Changes the file, wakes the engine and tells the windows.
    fn change<T>(&self, app: &AppHandle, change: impl FnOnce(&mut core::Bots) -> Result<T, String>) -> Result<T, String> {
        let result = core::change(&self.root, change)?;
        self.changed(app);
        Ok(result)
    }

    /// Notes the user's move of a session, which is done by now: a log that cannot be written must not say otherwise, or
    /// nothing could undo it, and every window still hears of the move.
    fn note_move(&self, app: &AppHandle, action: Action) {
        let noted = self.change(app, |bots| {
            bots.note(action);
            Ok(())
        });
        if let Err(error) = noted {
            report(&error);
            self.changed(app);
        }
    }

    fn changed(&self, app: &AppHandle) {
        let revision = self.revision.fetch_add(1, Ordering::Relaxed) + 1;
        let _ = app.emit(EVENT, revision);
        self.poke();
    }

    fn poke(&self) {
        *self.poked.lock().unwrap() = true;
        self.wake.notify_all();
    }

    fn token(&self, session: &str) -> Option<String> {
        use ring::rand::SecureRandom as _;
        let mut tokens = self.tokens.lock().unwrap();
        if let Some((token, _)) = tokens.iter().find(|(_, known)| *known == session) {
            return Some(token.clone());
        }
        let mut bytes = [0u8; 24];
        ring::rand::SystemRandom::new().fill(&mut bytes).ok()?;
        let token: String = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
        tokens.insert(token.clone(), session.into());
        Some(token)
    }

    fn session_of(&self, token: &str) -> Option<String> {
        self.tokens.lock().unwrap().get(token).cloned()
    }
}

fn state(app: &AppHandle) -> tauri::State<'_, Bots> {
    app.state::<Bots>()
}

fn report(error: &str) {
    eprintln!("ade: bots: {}", redact(error));
}

/// Opens the bots' socket, starts the engine and the readings a quit cut off. Called once, from setup.
pub fn start(app: &AppHandle) -> Result<(), String> {
    let handle = app.clone();
    crate::linked_hosts::mcp::listen(&mcp::socket_path(&state(app).root), move |token, tool, input| {
        let session = state(&handle).session_of(&token).ok_or("This session does not belong to a bot any more. Start a new one.")?;
        tools::for_session(&handle, &session, &tool, &input)
    })
    .map_err(|error| format!("bot tools unavailable: {error}"))?;
    engine::start(app)?;
    importer::resume(app);
    Ok(())
}

/// The MCP server a bot's session gets as it starts; `store` is the caller's, which holds its lock.
pub fn agent_mcp_server(app: &AppHandle, store: &Store, meta: &SessionMeta) -> Option<Value> {
    let bots = app.try_state::<Bots>()?;
    if meta.bot.is_empty() || core::load(&store.root).ok()?.bot(&meta.bot).is_err() {
        return None;
    }
    let exe = std::env::current_exe().ok()?;
    Some(mcp::server(&exe, &mcp::socket_path(&store.root), &bots.token(&meta.id)?))
}

/// What the session's next prompt starts with, and its mark: the bot's profile and memories, when the agent was not
/// told them yet or they changed. The mark goes into the session once the prompt went through (`briefed`).
pub fn brief(root: &Path, meta: &SessionMeta) -> Option<(String, String)> {
    if meta.bot.is_empty() || meta.private {
        return None;
    }
    let text = core::load(root).ok()?.brief(&meta.bot, meta.project()).ok()?;
    let mark = ring::digest::digest(&ring::digest::SHA256, text.as_bytes()).as_ref()[..8].iter().map(|byte| format!("{byte:02x}")).collect::<String>();
    let told = !meta.agent_session.is_empty() && meta.extra.get(BRIEFED).and_then(Value::as_str) == Some(&mark);
    (!told).then_some((text, mark))
}

/// The bot that wrote a prompt, and the session it wrote it in.
pub struct Author {
    pub bot: Bot,
    pub session: String,
    /// The job the prompt is of.
    pub job: Option<String>,
    /// Whose the session it goes to was when the prompt was allowed; empty for nobody's.
    pub owner: String,
}

impl Author {
    pub fn known(&self, root: &Path) -> core::Bots {
        core::load(root).unwrap_or_default()
    }

    /// Whether the bot may read `other`, so its text may bring it along.
    pub fn reads(&self, bots: &core::Bots, other: &SessionMeta) -> bool {
        tools::sees(bots, &self.bot, &self.session, other)
    }

    /// Why the prompt must not be sent any more: its job ended, or its session went to another bot, while it got ready.
    /// `owner` is the bot the session belongs to.
    pub fn refused(&self, root: &Path, owner: &str) -> Option<String> {
        if owner != self.owner {
            return Some("The session was given away before the bot's message was sent.".into());
        }
        let job = self.job.as_ref()?;
        let ended = core::load(root).is_ok_and(|bots| bots.job(job).is_ok_and(|job| job.state.ended()));
        ended.then(|| "The job ended before its message was sent.".into())
    }
}

const BRIEFED: &str = "bot_brief";

pub fn briefed(store: &mut Store, session: &str, mark: String) {
    if let Some(mut meta) = store.session(session) {
        meta.extra.insert(BRIEFED.into(), Value::String(mark));
        if let Err(error) = store.save_session(meta) {
            report(&error);
        }
    }
}

/// The sessions a job of a bot works in: the engine carries them on after a restart, nobody else does.
pub fn sessions_at_work(root: &Path) -> HashSet<String> {
    core::load(root).map(|bots| bots.jobs.iter().filter(|job| !job.state.ended() && !job.session.is_empty()).map(|job| job.session.clone()).collect()).unwrap_or_default()
}

/// Whether a job still owns the session, though no turn may run in it at the moment.
pub fn holds(app: &AppHandle, session: &str) -> bool {
    state(app).load().is_ok_and(|bots| bots.job_of(session).is_some())
}

/// Whether the bot looks for work on its own in the session: a suggestion is the news then, not the end of its turn.
pub fn looks(root: &Path, meta: &SessionMeta) -> bool {
    !meta.bot.is_empty() && core::load(root).is_ok_and(|bots| bots.job_of(&meta.id).is_some_and(|job| job.look))
}

/// Whether the bot has as many jobs at work as it may.
pub fn full(app: &AppHandle, bot: &str) -> bool {
    state(app).load().is_ok_and(|bots| bots.full(bot))
}

/// Why no scheduled run of the bot may start now.
pub fn refused(app: &AppHandle, bot: &str) -> Result<(), String> {
    let file = state(app).load()?;
    file.writable()?;
    if file.spent(bot, now_ms()) { Err("The bot used up what it may use in 24 hours.".into()) } else { Ok(()) }
}

/// Makes a scheduled run a job of `bot`, whose id is the run's, and starts it. Asked twice with one run, it starts one.
pub fn run_task(app: &AppHandle, run: &str, bot: &str, session: &str, project: &str, title: &str, prompt: &str) -> Result<String, String> {
    let bots = state(app);
    let file = bots.load()?;
    if file.job(run).is_err() {
        // Before the job is kept: one left in the queue would start later, after its run failed.
        file.writable()?;
        let job = Job { id: run.into(), bot: bot.into(), title: title.into(), prompt: prompt.into(), session: session.into(), project: project.into(), ..Job::default() };
        bots.change(app, |bots| bots.add_job(job, now_ms()))?;
    }
    engine::begin(app, run)
}

/// Cancels the job of run `run`, with what it handed on. False when the run is no bot's.
pub fn stop_run(app: &AppHandle, run: &str) -> Result<bool, String> {
    let bots = state(app);
    if bots.load()?.job(run).is_err() {
        return Ok(false);
    }
    engine::cancel(app, run)?;
    Ok(true)
}

/// Which of a bot's sessions the panel shows.
#[derive(Clone, Debug, PartialEq, Serialize, specta::Type)]
pub struct BotSession {
    pub id: String,
    pub bot: String,
    pub title: String,
    /// How its last answer or question starts.
    pub said: String,
    pub project: String,
    pub updated: u64,
    pub unread: bool,
    pub running: bool,
    pub asks: bool,
    pub failed: bool,
    pub archived: bool,
}

/// Everything the panel and the bots' pages show but the history of actions and the imported messages.
#[derive(Clone, Debug, PartialEq, Serialize, specta::Type)]
pub struct View {
    pub read_only: bool,
    pub bots: Vec<Bot>,
    pub memories: Vec<Memory>,
    pub jobs: Vec<Job>,
    pub rooms: Vec<Room>,
    pub approvals: Vec<Approval>,
    pub sessions: Vec<BotSession>,
    pub imports: Vec<Import>,
    pub revision: u64,
}

fn view(app: &AppHandle) -> Result<View, String> {
    let bots = state(app);
    let revision = bots.revision.load(Ordering::Relaxed);
    let core::Bots { read_only, bots: profiles, memories, jobs, rooms, approvals, .. } = bots.load()?;
    let sessions = {
        let store = app.state::<Mutex<Store>>();
        let store = store.lock().unwrap();
        let statuses = app.state::<Sessions>().statuses(store.running());
        store
            .sessions()
            .into_iter()
            .filter(|meta| !meta.bot.is_empty() && !meta.private)
            .map(|meta| BotSession {
                running: statuses.contains_key(&meta.id),
                asks: statuses.get(&meta.id) == Some(&ade_core::sidebar::Status::NeedsYou),
                project: meta.project().to_string(),
                id: meta.id,
                bot: meta.bot,
                title: meta.title,
                said: meta.said,
                updated: meta.updated,
                unread: meta.unread,
                failed: meta.failed,
                archived: meta.archived,
            })
            .collect()
    };
    Ok(View { read_only, bots: profiles, memories, jobs, rooms, approvals, sessions, imports: core::plan::all(&bots.root), revision })
}

/// A change the user makes to the bots. Everything goes through one command, so the window's permission list and the
/// page's code name it once.
#[derive(Clone, Debug, Deserialize, Serialize, specta::Type)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum BotChange {
    Save {
        bot: Bot,
    },
    Clone {
        bot: String,
    },
    State {
        bot: String,
        state: BotState,
    },
    ReadOnly {
        on: bool,
    },
    /// An empty text removes the memory; its earlier versions stay.
    Remember {
        memory: Memory,
        text: String,
    },
    Decide {
        memory: String,
        accept: bool,
    },
    Undo {
        memory: String,
    },
    /// A job that follows a procedure, or a proposal for one, before it holds.
    Test {
        memory: String,
    },
    /// The bot writes down how something was done in `session` and proposes it as a procedure.
    Learn {
        bot: String,
        session: String,
        what: String,
    },
    Start {
        job: Job,
        /// Files of the attachment store the prompt goes with.
        #[serde(default)]
        attachments: Vec<String>,
    },
    Accept {
        job: String,
        yes: bool,
    },
    Cancel {
        job: String,
    },
    Resume {
        job: String,
        text: String,
    },
    HandOver {
        job: String,
        bot: String,
    },
    Read {
        jobs: Vec<String>,
    },
    Room {
        id: String,
        name: String,
        members: Vec<String>,
    },
    Post {
        room: String,
        text: String,
        attachments: Vec<String>,
    },
    /// Writes the bot's profile into its project, for everyone who works there.
    Share {
        bot: String,
    },
    /// A conversation with the bot alone, in its own folder or `project`.
    Open {
        bot: String,
        project: String,
    },
    /// Gives a session to a bot, or takes it from one with an empty `bot`. Its history stays. Makes the id of this handoff.
    Attach {
        session: String,
        bot: String,
    },
    /// Undoes that handoff: the session's bot and account are again those of before it. Refused after a newer one.
    HandBack {
        session: String,
        handoff: String,
    },
    Approve {
        approval: String,
        yes: bool,
    },
    /// The user takes the bot's browser and device over, or hands them back.
    Take {
        bot: String,
        on: bool,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize, specta::Type)]
pub struct Changed {
    pub view: View,
    /// The id of what was made: a bot, a job, a session or a conversation.
    pub made: String,
}

/// What a change did. It is kept by now, so a view that cannot be read must not say otherwise: the page asks for it again.
#[derive(Clone, Debug, PartialEq, Serialize, specta::Type)]
pub struct Outcome {
    pub view: Option<View>,
    /// The id of what was made, or of the handoff that `HandBack` undoes.
    pub made: String,
    /// The account a session goes on under with its history, when its move changed that; empty for the agent's default.
    pub account: Option<String>,
}

/// A bot's agent must take the MCP server over ACP on this computer.
fn check_command(bot: &Bot) -> Result<(), String> {
    let command = if bot.command.is_empty() { default_command() } else { bot.command.clone() };
    if ade_core::agents::attaches(&command) || ade_core::agents::speaks_codex(&command) || !ade_core::agents::abilities(&command).side_turns {
        return Err("A bot needs an agent that speaks ACP on this computer, such as \"agent acp\". This one cannot take the bots' tools.".into());
    }
    Ok(())
}

fn default_command() -> Vec<String> {
    vec!["agent".into(), "acp".into()]
}

/// Returns the id of what was made. `account` is told the account a move put a session on.
fn apply(app: &AppHandle, change: BotChange, account: &mut Option<String>) -> Result<String, String> {
    let bots = state(app);
    let now = now_ms();
    let made = ipc::new_id();
    let user = |tool: &str, what: String| Action { at: now, tool: tool.into(), what, ok: true, ..Action::default() };
    match change {
        BotChange::Save { mut bot } => {
            check_command(&bot)?;
            if !bot.project.is_empty() && !Path::new(&bot.project).is_dir() {
                return Err(format!("{} is not a folder on this computer.", bot.project));
            }
            if bot.id.is_empty() {
                (bot.id, bot.created) = (made, now);
                bot.avatar = if bot.avatar == 0 { now as u32 } else { bot.avatar };
            }
            let id = bot.id.clone();
            bots.change(app, |bots| bots.save(bot, now))?;
            return Ok(id);
        }
        BotChange::Clone { bot } => {
            bots.change(app, |bots| bots.clone_bot(&bot, &made, now))?;
            return Ok(made);
        }
        BotChange::State { bot, state } => {
            let running = bots.change(app, |bots| {
                bots.set_state(&bot, state, now)?;
                Ok(bots.jobs.iter().filter(|job| job.bot == bot && !job.state.ended()).map(|job| job.session.clone()).collect::<Vec<_>>())
            })?;
            if state != BotState::Active {
                stop(app, &running);
            }
        }
        BotChange::ReadOnly { on } => bots.change(app, |bots| {
            bots.read_only = on;
            Ok(())
        })?,
        BotChange::Remember { mut memory, text } => {
            if memory.id.is_empty() {
                memory.id.clone_from(&made);
            }
            let id = memory.id.clone();
            bots.change(app, |bots| bots.remember(memory, Version { text: text.trim().into(), at: now, by_user: true, ..Version::default() }))?;
            return Ok(id);
        }
        BotChange::Decide { memory, accept } => bots.change(app, |bots| bots.decide(&memory, accept))?,
        BotChange::Undo { memory } => bots.change(app, |bots| bots.undo(&memory, now))?,
        BotChange::Test { memory } => {
            let all = bots.load()?;
            let memory = all.memories.iter().find(|saved| saved.id == memory).ok_or("The memory no longer exists.")?;
            let version = memory.proposed.as_ref().or_else(|| memory.current()).ok_or("There is nothing to test.")?;
            let prompt = format!(
                "Test this procedure as if the task came up now. Follow it word for word, then say what worked, what was unclear and what you would change. Do not save anything.\n\n# {}\n\n{}",
                memory.title, version.text
            );
            let job = Job { id: made.clone(), bot: memory.bot.clone(), title: format!("Test: {}", memory.title), prompt, ..Job::default() };
            bots.change(app, |bots| bots.writable().and_then(|()| bots.add_job(job, now)))?;
            return Ok(made);
        }
        BotChange::Learn { bot, session, what } => {
            let prompt = format!(
                "The user showed how something is done in ade://session/{session}. Read it with session_read. {what}\n\nWrite the steps down so you can do it alone: what starts it, the inputs, each step with its tool, the decisions, how to check the result, and when to ask. Propose it with memory_propose and kind \"procedure\", with a short title. Do not do the task."
            );
            let job = Job { id: made.clone(), bot, title: "Learn a procedure".into(), prompt, reads: vec![session], ..Job::default() };
            bots.change(app, |bots| bots.writable().and_then(|()| bots.add_job(job, now)))?;
            return Ok(made);
        }
        BotChange::Start { mut job, attachments } => {
            ipc::validate_attachments(&app.state::<Mutex<Store>>().lock().unwrap(), &attachments)?;
            if job.id.is_empty() {
                job.id.clone_from(&made);
            }
            if job.title.trim().is_empty() {
                job.title = job.prompt.lines().next().unwrap_or_default().chars().take(80).collect();
            }
            // What a page may say about a job; the rest is the engine's.
            let id = job.id.clone();
            let Job { id: _, bot, title, prompt, budget, links, about, project, worktree, no_merge, session, .. } = job;
            let reads = core::linked(&prompt);
            let files: String = attachments.iter().map(|file| format!("\n- {file}")).collect();
            let prompt = if files.is_empty() { prompt } else { format!("{prompt}\n\nAttached:{files}") };
            let mut job = Job { id: id.clone(), bot, title, prompt, budget, links, about, reads, project, worktree, no_merge, session, ..Job::default() };
            if !job.about.is_empty() {
                let store = app.state::<Mutex<Store>>();
                let store = store.lock().unwrap();
                let about = store.session(&job.about).ok_or("The session no longer exists.")?;
                if about.private {
                    return Err("A private conversation is not kept, so no bot can read it.".into());
                }
                if about.bot == job.bot {
                    return Err("This is the bot's own session. Write to it here.".into());
                }
                // It goes on in the conversation it had about this session.
                let before = bots.load()?.jobs.into_iter().rev().find(|other| other.about == job.about && other.bot == job.bot && !other.session.is_empty());
                job.session = before.map(|before| before.session).filter(|id| store.session(id).is_some_and(|meta| meta.bot == job.bot && !meta.archived)).unwrap_or_default();
            }
            bots.change(app, |bots| bots.writable().and_then(|()| bots.add_job(job, now)))?;
            return Ok(id);
        }
        BotChange::Accept { job, yes } => bots.change(app, |bots| bots.accept(&job, yes, now))?,
        BotChange::Cancel { job } => {
            let title = bots.load()?.job(&job)?.title.clone();
            engine::cancel(app, &job)?;
            bots.change(app, |bots| {
                bots.note(user("job_cancel", title));
                Ok(())
            })?;
        }
        BotChange::Resume { job, text } => {
            let text = if text.trim().is_empty() { "Go on where you stopped. Check what is already done before you repeat a step.".to_string() } else { text };
            let session = bots.load()?.job(&job)?.session.clone();
            let seq = engine::next_seq(app, &session);
            bots.change(app, |bots| bots.writable().and_then(|()| bots.resume(&job, &text, seq, now)))?;
        }
        BotChange::HandOver { job, bot } => {
            let from = bots.change(app, |bots| bots.writable().and_then(|()| bots.hand_over(&job, &bot, now)))?;
            stop(app, &from.into_iter().collect::<Vec<_>>());
        }
        BotChange::Read { jobs } => bots.change(app, |bots| jobs.iter().try_for_each(|job| bots.read(job)))?,
        BotChange::Room { id, name, members } => {
            let id = if id.is_empty() { made } else { id };
            bots.change(app, |bots| bots.save_room(Room { id: id.clone(), name, members, ..Room::default() }, now))?;
            return Ok(id);
        }
        BotChange::Post { room, text, attachments } => {
            ipc::validate_attachments(&app.state::<Mutex<Store>>().lock().unwrap(), &attachments)?;
            bots.change(app, |bots| bots.writable().and_then(|()| bots.post(&room, Message { id: made.clone(), text, attachments, at: now, ..Message::default() }, now)))?;
            return Ok(made);
        }
        BotChange::Share { bot } => {
            let bot = bots.load()?.bot(&bot)?.clone();
            if bot.project.is_empty() {
                return Err("Choose the bot's project first.".into());
            }
            return core::shared::write(Path::new(&bot.project), &bot).map(|path| path.to_string_lossy().into_owned());
        }
        BotChange::Open { bot, project } => {
            let all = bots.load()?;
            all.writable()?;
            let bot = all.bot(&bot)?.clone();
            let id = format!("b{made}");
            engine::make_session(app, &bot, &id, engine::Place { project: &project, ..Default::default() }, "", &[])?;
            bots.changed(app);
            let (app, session) = (app.clone(), id.clone());
            tauri::async_runtime::spawn(async move { engine::settle(&app, &session, &bot).await.unwrap_or_else(|error| report(&error)) });
            return Ok(id);
        }
        BotChange::Attach { session, bot } => {
            *account = attach(app, &session, &bot, &made)?;
            let what = if bot.is_empty() { "Taken from its bot" } else { "Given to the bot" };
            bots.note_move(app, Action { bot, session, ..user("session_attach", what.into()) });
            return Ok(made);
        }
        BotChange::HandBack { session, handoff } => {
            let mut bot = String::new();
            *account = move_session(app, &session, |bots, meta| {
                bot.clone_from(&meta.bot);
                hand_back(meta, &handoff, |bot, meta| bots.bot(bot).and_then(|_| can_have_bot(meta)))
            })?;
            bots.note_move(app, Action { bot, session, ..user("session_attach", "The handoff was undone".into()) });
        }
        BotChange::Approve { approval, yes } => return tools::decide(app, &approval, yes).map(|()| approval),
        BotChange::Take { bot, on } => bots.change(app, |bots| {
            let mut bot = bots.bot(&bot)?.clone();
            bot.computer.taken = on;
            bots.note(Action { bot: bot.id.clone(), ..user("computer_take", if on { "The user took over".into() } else { "Handed back to the bot".into() }) });
            bots.save(bot, now)
        })?,
    }
    Ok(String::new())
}

/// Puts a session under a bot, or under none. Its agent starts again with the bot's tools, or without them, at the
/// next prompt; the conversation goes on.
fn attach(app: &AppHandle, session: &str, bot: &str, handoff: &str) -> Result<Option<String>, String> {
    move_session(app, session, |bots, meta| {
        if bot.is_empty() {
            hand(meta, &Bot::default(), handoff);
            return Ok(());
        }
        let bot = bots.bot(bot)?;
        can_have_bot(meta)?;
        hand(meta, bot, handoff);
        Ok(())
    })
}

fn can_have_bot(meta: &SessionMeta) -> Result<(), String> {
    if meta.private {
        return Err("A private conversation is not kept, so no bot can have it.".into());
    }
    check_command(&Bot { command: ipc::command_of(meta), ..Bot::default() })
        .map_err(|_| "This session's agent cannot take the bots' tools. Start a session with \"agent acp\" for the bot instead.".to_string())
}

/// The last handoff of a session, which `hand_back` can undo: its id, the bot and account before it, and the account it
/// left, null once the user chose another.
const HANDOFF: &str = "bot_handoff";

/// Puts the session under `bot`, one without an id for none, and on its account when it has one.
fn hand(meta: &mut SessionMeta, bot: &Bot, handoff: &str) {
    let account = if bot.account.is_empty() { meta.account.clone() } else { bot.account.clone() };
    let before = meta.account.clone();
    use_account(meta, &account);
    let had = std::mem::replace(&mut meta.bot, bot.id.clone());
    meta.extra.insert(HANDOFF.into(), serde_json::json!({ "id": handoff, "bot": had, "account": before, "left": account }));
}

/// An agent's session belongs to the account it was made on: on another one the next prompt starts a new session and
/// carries the history.
fn use_account(meta: &mut SessionMeta, account: &str) {
    if meta.account != account {
        meta.account = account.into();
        meta.handoff |= !meta.agent_session.is_empty();
        meta.agent_session.clear();
    }
}

/// The user chose the session's account or agent: to undo its last handoff must not change the account any more, not even
/// when the choice came back to the bot's. False when no handoff was left to tell.
pub fn account_chosen(meta: &mut SessionMeta) -> bool {
    let Some(Value::Object(last)) = meta.extra.get_mut(HANDOFF) else { return false };
    last.insert("left".into(), Value::Null).is_some_and(|left| !left.is_null())
}

/// `allowed` says whether the bot of before can have the session as it is now.
fn hand_back(meta: &mut SessionMeta, handoff: &str, allowed: impl Fn(&str, &SessionMeta) -> Result<(), String>) -> Result<(), String> {
    let last = meta.extra.get(HANDOFF).cloned().unwrap_or_default();
    let of = |key: &str| last.get(key).and_then(Value::as_str).unwrap_or_default();
    if handoff.is_empty() || of("id") != handoff {
        return Err("The session has changed hands since. Nothing was undone.".into());
    }
    if !of("bot").is_empty() {
        allowed(of("bot"), meta)?;
    }
    meta.bot = of("bot").into();
    // An account chosen after the handoff is the user's own.
    if last.get("left").and_then(Value::as_str) == Some(meta.account.as_str()) {
        use_account(meta, of("account"));
    }
    // Emptied, not removed: the store brings a missing field back.
    meta.extra.insert(HANDOFF.into(), Value::Null);
    Ok(())
}

/// Changes whose session it is, while nothing runs in it. The bots' file is held meanwhile, before the store as
/// everywhere: a job starts in the session either before the look or after the move. Returns the account it goes on under
/// when that changed.
fn move_session(app: &AppHandle, session: &str, change: impl FnOnce(&core::Bots, &mut SessionMeta) -> Result<(), String>) -> Result<Option<String>, String> {
    let sessions = app.state::<Sessions>();
    // A turn stops running a moment before its end is in the log, and what is not there yet would be lost with its agent.
    for _ in 0..50 {
        if app.state::<Mutex<Store>>().lock().unwrap().running().contains(session) || !sessions.writes(session) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    core::hold(&state(app).root, |bots| move_held(bots, &mut app.state::<Mutex<Store>>().lock().unwrap(), &sessions, session, change))
}

/// `move_session` with the bots' file and the store held.
fn move_held(bots: &core::Bots, store: &mut Store, sessions: &Sessions, session: &str, change: impl FnOnce(&core::Bots, &mut SessionMeta) -> Result<(), String>) -> Result<Option<String>, String> {
    bots.writable()?;
    if bots.job_of(session).is_some() {
        return Err("A job of a bot still runs here. Cancel it or wait for it first.".into());
    }
    let mut meta = store.session(session).ok_or("The session no longer exists.")?;
    if store.running().contains(session) {
        return Err("Wait for the turn to end first.".into());
    }
    if sessions.writes(session) {
        return Err("The last turn is not saved yet. Try again in a moment. If this stays, copy what you need and reopen the session.".into());
    }
    let before = meta.account.clone();
    change(bots, &mut meta)?;
    let account = (meta.account != before).then(|| meta.account.clone());
    // Emptied, not removed: the store brings a missing field back.
    meta.extra.insert(BRIEFED.into(), Value::Null);
    store.save_session(meta)?;
    // Under the store's lock: what the old agent still had to say must not put its session back.
    sessions.forget(session);
    Ok(account)
}

/// Stops the turns of jobs in `sessions`. One the user started there meanwhile goes on.
fn stop(app: &AppHandle, sessions: &[String]) {
    for session in sessions.iter().filter(|session| !session.is_empty()) {
        if let Err(error) = ipc::cancel_work(app.state::<Sessions>(), session, |work| !work.is_empty()) {
            report(&error);
        }
    }
}

/// Runs `work` off the window's thread: it reads and writes files, and may wait for a session.
async fn work<T: Send + 'static>(app: AppHandle, work: impl FnOnce(&AppHandle) -> Result<T, String> + Send + 'static) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(move || work(&app)).await.map_err(|error| error.to_string())?
}

#[tauri::command]
pub async fn bots_view(app: AppHandle) -> Result<View, String> {
    work(app, view).await
}

#[tauri::command]
pub async fn bots_change(app: AppHandle, change: BotChange) -> Result<Outcome, String> {
    work(app, move |app| {
        let mut account = None;
        let made = apply(app, change, &mut account)?;
        let view = view(app).inspect_err(|error| report(error)).ok();
        Ok(Outcome { view, made, account })
    })
    .await
}

/// The pickers a session of `command` under `account` has on `model`: its models, thinking levels and permission modes. The agent
/// starts once, in an empty folder, and closes.
#[tauri::command]
pub async fn bots_options(app: AppHandle, command: Vec<String>, account: String, model: String) -> Result<Vec<ade_core::event::ConfigOption>, String> {
    use crate::providers::probe;
    let bot = Bot { command, account, ..Bot::default() };
    check_command(&bot)?;
    let command = if bot.command.is_empty() { default_command() } else { bot.command };
    let folder = probe::scratch()?;
    let cwd = folder.path().to_string_lossy().into_owned();
    let (line, mut launch) = {
        let store = app.state::<Mutex<Store>>();
        let store = store.lock().unwrap();
        ipc::launch_of(&store, &SessionMeta { command, account: bot.account, cwd: cwd.clone(), ..SessionMeta::default() })
    };
    launch.mcp_servers.clear();
    let late = "The agent did not list its models in time. Type the name instead.".to_string();
    probe::within(crate::providers::PROBE_LIMIT, late, ade_core::agents::options(&line, &launch, &cwd, &model)).await.map_err(|error| redact(&error))
}

/// The bots the project keeps in `.agents/bots`, as a form starts with them.
#[tauri::command]
pub async fn bots_shared(app: AppHandle, project: String) -> Result<Vec<Bot>, String> {
    work(app, move |_| core::shared::read(Path::new(&project))).await
}

/// A bot's form filled in from a sentence about what it should do. Nothing is saved.
#[tauri::command]
pub async fn bots_draft(app: AppHandle, text: String, command: Vec<String>) -> Result<Bot, String> {
    work(app, move |app| {
        if text.trim().is_empty() {
            return Err("Say what the bot should do.".into());
        }
        let bot = Bot { command, ..Bot::default() };
        check_command(&bot)?;
        let folder = state(app).root.join("bots").join("draft");
        draft(&importer::ask(app, &folder, bot.command, format!("{DRAFT}\n\n{}", text.trim()))?)
    })
    .await
}

const DRAFT: &str = "Write the profile of a software project's helper bot from the wish below. Answer with one JSON object and nothing else: {\"name\": one or two words, \"role\": one line of at most 60 characters, \"instructions\": what it does, how it checks its work, when it asks the user and what it reports, in the wish's language, at most 250 words}. Add nothing the wish does not call for, and no permission it does not name.\n\n# The wish";

fn draft(answer: &str) -> Result<Bot, String> {
    let object = answer.find('{').zip(answer.rfind('}')).filter(|(from, to)| from < to).and_then(|(from, to)| serde_json::from_str::<Value>(&answer[from..=to]).ok());
    let Some(object) = object else { return Err("The agent did not answer with a profile. Try again, or fill the form in yourself.".into()) };
    let text = |key: &str, max: usize| object[key].as_str().unwrap_or_default().trim().chars().take(max).collect::<String>();
    let bot = Bot { name: text("name", 60), role: text("role", 120), instructions: text("instructions", 32_000), ..Bot::default() };
    if bot.name.is_empty() || bot.instructions.is_empty() { Err("The agent's answer has no name or no instructions. Try again, or fill the form in yourself.".into()) } else { Ok(bot) }
}

/// What a bot did, newest first; of every bot when `bot` is empty.
#[tauri::command]
pub async fn bots_log(app: AppHandle, bot: String) -> Result<Vec<Action>, String> {
    work(app, move |app| Ok(state(app).load()?.log.into_iter().rev().filter(|action| bot.is_empty() || action.bot == bot).collect())).await
}

/// A bot's tool from its page: the same tool, rights, confirmation and history as when the bot calls it.
#[tauri::command]
pub async fn bots_act(app: AppHandle, session: String, tool: String, input: Value) -> Result<Value, String> {
    work(app, move |app| tools::for_user(app, &session, &tool, &input)).await
}

#[derive(Clone, Debug, PartialEq, Serialize, specta::Type)]
pub struct Packages {
    pub path: String,
    pub packages: Vec<importer::Offer>,
}

/// Where the Grok Bot app keeps its own copy on this computer; empty when it has none.
#[tauri::command]
pub async fn bots_import_local(app: AppHandle) -> Result<String, String> {
    work(app, |_| Ok(std::env::home_dir().and_then(|home| core::import::local_copy(&home)).map(|path| path.to_string_lossy().into_owned()).unwrap_or_default())).await
}

/// What a file, a ZIP or a folder holds. It changes nothing.
#[tauri::command]
pub async fn bots_import_read(app: AppHandle, path: String) -> Result<Packages, String> {
    work(app, move |app| Ok(Packages { packages: importer::offers(app, &path)?, path })).await
}

/// Takes the chosen conversations of one package into an import, a new one or `into`, and starts to read them.
#[tauri::command]
pub async fn bots_import_take(app: AppHandle, path: String, package: u32, chosen: Vec<String>, into: String, command: Vec<String>) -> Result<Changed, String> {
    work(app, move |app| {
        let made = importer::take(app, &path, package as usize, &chosen, &into, command)?;
        Ok(Changed { view: view(app)?, made })
    })
    .await
}

/// Goes on with the reading of an import, or pauses it.
#[tauri::command]
pub async fn bots_import_run(app: AppHandle, id: String, on: bool) -> Result<View, String> {
    work(app, move |app| importer::run(app, &id, on).and_then(|()| view(app))).await
}

/// A routine of an import as the user completed it.
#[tauri::command]
pub async fn bots_import_routine(app: AppHandle, id: String, routine: Routine) -> Result<View, String> {
    work(app, move |app| importer::routine(app, &id, routine).and_then(|()| view(app))).await
}

#[derive(Clone, Debug, PartialEq, Serialize, specta::Type)]
pub struct PlanView {
    pub items: Vec<Item>,
    pub routines: Vec<RoutineView>,
}

#[derive(Clone, Debug, PartialEq, Serialize, specta::Type)]
pub struct RoutineView {
    pub routine: Routine,
    /// When it would run next. Nothing is sent and nothing starts.
    pub next: Vec<u64>,
}

/// What applying the import to `bot`, or to a new one when empty, would change.
#[tauri::command]
pub async fn bots_import_plan(app: AppHandle, id: String, bot: String) -> Result<PlanView, String> {
    work(app, move |app| importer::plan(app, &id, &bot)).await
}

#[tauri::command]
pub async fn bots_import_apply(app: AppHandle, id: String, bot: String, chosen: Vec<String>, enable: bool) -> Result<Changed, String> {
    work(app, move |app| {
        let made = importer::apply(app, &id, &bot, &chosen, enable)?;
        Ok(Changed { view: view(app)?, made })
    })
    .await
}

#[tauri::command]
pub async fn bots_import_undo(app: AppHandle, id: String) -> Result<View, String> {
    work(app, move |app| importer::undo(app, &id).and_then(|()| view(app))).await
}

/// The messages of one imported conversation.
#[tauri::command]
pub async fn bots_import_history(app: AppHandle, id: String, conversation: String) -> Result<core::import::Conversation, String> {
    work(app, move |app| core::plan::history(&state(app).root, &id)?.into_iter().find(|one| one.id == conversation).ok_or_else(|| "The conversation is not in this import.".into())).await
}

#[tauri::command]
pub fn bots_import_prompt() -> String {
    core::import::EXPORT_PROMPT.into()
}

/// The bot's own browser tab, by which its page places it in the window: opened at `url`, or empty when it has none
/// and `url` is empty.
#[tauri::command]
pub async fn bots_browser(app: AppHandle, bot: String, url: String) -> Result<String, String> {
    work(app, move |app| computer::tab(app, &bot, &url)).await
}

#[cfg(test)]
mod tests {
    use super::*;

    const BINDINGS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../web/src/bots-bindings.ts");

    /// The web's types for this module follow the Rust ones: `UPDATE_BINDINGS=1 cargo test -p ade-tauri` rewrites them.
    #[test]
    fn bots_bindings_match_the_rust_types() {
        let types = specta_util::Remapper::new().dangerous_bigints_as_number().remap_types(
            specta::Types::default()
                .register::<View>()
                .register::<BotChange>()
                .register::<Changed>()
                .register::<Outcome>()
                .register::<Action>()
                .register::<Packages>()
                .register::<PlanView>()
                .register::<core::import::Conversation>(),
        );
        let header = "// `UPDATE_BINDINGS=1 cargo test -p ade-tauri` regenerates this file from the Rust types of `ade/tauri/src/bots.rs` and `ade/core/src/bots`.";
        let bindings = specta_typescript::Typescript::default().header(header).export(&types, specta_serde::PhasesFormat).unwrap();
        if std::env::var_os("UPDATE_BINDINGS").is_some() {
            std::fs::write(BINDINGS, &bindings).unwrap();
        }
        // The web's formatter rewrites the file: layout and separators are not compared.
        let plain = |text: &str| text.chars().filter(|c| !c.is_whitespace() && !matches!(c, ',' | ';' | '|' | '*' | '/')).collect::<String>();
        assert!(
            plain(&std::fs::read_to_string(BINDINGS).unwrap_or_default()) == plain(&bindings),
            "ade/web/src/bots-bindings.ts is stale: run UPDATE_BINDINGS=1 cargo test -p ade-tauri, then oxfmt on it"
        );
    }

    #[test]
    fn only_an_acp_agent_on_this_computer_takes_a_bot() {
        let with = |command: &[&str]| check_command(&Bot { command: command.iter().map(|part| part.to_string()).collect(), ..Bot::default() });
        assert!(with(&[]).is_ok() && with(&["agent", "acp"]).is_ok());
        assert!(with(&["agent", "serve"]).is_err() || !ade_core::agents::attaches(&["agent".into(), "serve".into()]));
        assert!(with(&["codex", "app-server"]).is_err());
    }

    #[test]
    fn a_handoff_is_undone_with_its_account_and_only_until_the_next_one() {
        let bot = |id: &str, account: &str| Bot { id: id.into(), account: account.into(), ..Bot::default() };
        let mut meta = SessionMeta { account: "mine".into(), ..SessionMeta::default() };
        hand(&mut meta, &bot("a", "work"), "1");
        assert_eq!((meta.bot.as_str(), meta.account.as_str()), ("a", "work"));
        hand_back(&mut meta, "1", |_, _| Ok(())).unwrap();
        assert_eq!((meta.bot.as_str(), meta.account.as_str()), ("", "mine"));
        assert!(hand_back(&mut meta, "1", |_, _| Ok(())).is_err(), "once");

        hand(&mut meta, &bot("a", ""), "2");
        assert_eq!(meta.account, "mine", "a bot without an account keeps the session's");
        hand(&mut meta, &bot("b", "work"), "3");
        assert!(hand_back(&mut meta, "2", |_, _| Ok(())).is_err(), "a newer handoff stands");
        assert!(hand_back(&mut meta, "3", |_, _| Err("gone".into())).is_err(), "its bot cannot have it");
        assert_eq!((meta.bot.as_str(), meta.account.as_str()), ("b", "work"));
        hand_back(&mut meta, "3", |_, _| Ok(())).unwrap();
        assert_eq!((meta.bot.as_str(), meta.account.as_str()), ("a", "mine"));

        hand(&mut meta, &bot("b", "work"), "4");
        meta.account = "other".into();
        hand_back(&mut meta, "4", |_, _| Ok(())).unwrap();
        assert_eq!(meta.account, "other", "an account chosen since stays");

        hand(&mut meta, &bot("b", "work"), "5");
        assert!(account_chosen(&mut meta) && !account_chosen(&mut meta), "told once");
        hand_back(&mut meta, "5", |_, _| Ok(())).unwrap();
        assert_eq!(meta.account, "work", "also when the choice came back to the bot's");

        meta.account.clear();
        hand(&mut meta, &bot("a", ""), "6");
        account_chosen(&mut meta);
        hand_back(&mut meta, "6", |_, _| Ok(())).unwrap();
        assert_eq!(meta.account, "", "the default account too");
    }

    #[test]
    fn an_undone_handoff_stays_undone_in_the_store_and_carries_the_history_to_the_other_account() {
        let folder = tempfile::tempdir().unwrap();
        let mut store = Store::open(folder.path()).unwrap();
        let mut meta = SessionMeta { id: "s".into(), account: "mine".into(), agent_session: "of mine".into(), ..SessionMeta::default() };
        hand(&mut meta, &Bot { id: "a".into(), account: "work".into(), ..Bot::default() }, "1");
        assert!(meta.agent_session.is_empty() && meta.handoff, "the other account does not know the agent's session");
        (meta.agent_session, meta.handoff) = ("of work".into(), false);
        store.save_session(meta).unwrap();
        let mut meta = store.session("s").unwrap();
        hand_back(&mut meta, "1", |_, _| Ok(())).unwrap();
        assert!(meta.agent_session.is_empty() && meta.handoff);
        store.save_session(meta).unwrap();
        drop(store);
        let mut meta = Store::open(folder.path()).unwrap().session("s").unwrap();
        assert_eq!((meta.bot.as_str(), meta.account.as_str()), ("", "mine"));
        assert!(hand_back(&mut meta, "1", |_, _| Ok(())).is_err(), "once");
    }

    #[test]
    fn a_handoff_is_not_undone_while_a_turn_the_recorder_took_is_not_saved() {
        let undone = |breaks: bool| {
            let folder = tempfile::tempdir().unwrap();
            let mut store = Store::open(folder.path()).unwrap();
            let mut meta = SessionMeta { id: "s".into(), ..SessionMeta::default() };
            hand(&mut meta, &Bot { id: "a".into(), account: "work".into(), ..Bot::default() }, "1");
            store.save_session(meta.clone()).unwrap();
            let (log, _) = store.open_session("s").unwrap();
            let (sessions, batch) = Sessions::with_a_turn_in_the_recorders_hand(folder.path(), &meta);
            assert_eq!(batch.len(), 4, "the channel is empty");
            let back = |store: &mut Store| move_held(&core::Bots::default(), store, &sessions, "s", |_, meta| hand_back(meta, "1", |_, _| Ok(())));
            assert!(back(&mut store).unwrap_err().contains("not saved"));
            if breaks {
                // The log refuses to go on in a file that something else wrote to.
                use std::io::Write as _;
                std::fs::OpenOptions::new().append(true).open(store.session_log("s")).unwrap().write_all(b"x").unwrap();
            }
            assert_eq!(sessions.save_batch("s", &log, &batch).is_err(), breaks);
            let undone = back(&mut store);
            let kept = ade_core::store::try_read_records(&store.session_log("s"));
            assert!(breaks || kept.unwrap() == batch, "the whole turn is in the log");
            (undone.map_err(|error| error.contains("not saved")), store.session("s").unwrap().bot)
        };
        assert_eq!(undone(false), (Ok(Some(String::new())), String::new()), "back with its own account");
        assert_eq!(undone(true), (Err(true), "a".into()), "what only the window shows is not dropped");
    }

    #[test]
    fn a_prompt_is_refused_once_its_session_changed_hands() {
        let folder = tempfile::tempdir().unwrap();
        let to = |owner: &str, job: Option<&str>| Author { bot: Bot { id: "a".into(), ..Bot::default() }, session: "own".into(), job: job.map(Into::into), owner: owner.into() };
        for job in [None, Some("j")] {
            assert!(to("b", job).refused(folder.path(), "b").is_none());
            assert!(to("b", job).refused(folder.path(), "").is_some() && to("", job).refused(folder.path(), "b").is_some());
        }
    }

    #[test]
    fn a_session_whose_agent_was_switched_goes_to_no_bot() {
        let with = |command: &[&str]| can_have_bot(&SessionMeta { command: command.iter().map(|part| part.to_string()).collect(), ..SessionMeta::default() });
        assert!(with(&["agent", "acp"]).is_ok() && with(&["codex", "app-server"]).is_err());
        assert!(can_have_bot(&SessionMeta { private: true, ..SessionMeta::default() }).is_err());
    }

    #[test]
    fn a_draft_takes_the_profile_out_of_the_answer_and_nothing_else() {
        let bot = draft("Here it is:\n```json\n{\"name\": \" Ana \", \"role\": \"QA\", \"instructions\": \"Test.\", \"access\": \"operate\"}\n```").unwrap();
        assert_eq!(bot, Bot { name: "Ana".into(), role: "QA".into(), instructions: "Test.".into(), ..Bot::default() });
        assert!(draft("no").is_err() && draft("} {").is_err() && draft("{\"name\": \"Ana\"}").is_err());
    }

    #[test]
    fn a_brief_is_told_once_and_again_after_a_correction() {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path();
        core::change(root, |bots| {
            bots.save(Bot { id: "b".into(), name: "Ana".into(), ..Bot::default() }, 1)?;
            bots.remember(Memory { id: "m".into(), bot: "b".into(), ..Memory::default() }, Version { text: "Mondays".into(), ..Version::default() })
        })
        .unwrap();
        let mut meta = SessionMeta { bot: "b".into(), ..SessionMeta::default() };
        let (text, mark) = brief(root, &meta).unwrap();
        assert!(text.contains("Mondays"));
        meta.extra.insert(BRIEFED.into(), Value::String(mark));
        assert!(brief(root, &meta).is_some(), "an agent session that never started was not told");
        meta.agent_session = "a".into();
        assert!(brief(root, &meta).is_none());
        core::change(root, |bots| bots.remember(Memory { id: "m".into(), bot: "b".into(), ..Memory::default() }, Version { text: "Fridays".into(), ..Version::default() })).unwrap();
        assert!(brief(root, &meta).unwrap().0.contains("Fridays"));
        assert!(brief(root, &SessionMeta::default()).is_none(), "a session without a bot is told nothing");
    }
}
