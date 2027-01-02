//! Starts the bots' jobs in sessions and follows them. What a job did is read from its session's records, as for the
//! scheduled runs, and what it is to be told waits in the job (`Job::next`) until the records show it, so a restart
//! neither loses nor repeats a message. The file is written only when something changed.

use std::collections::HashMap;
use std::path::Path;
use std::sync::Mutex;
use std::time::Duration;

use crate::shell::AppHandle;
use ade_core::bots::{Bot, BotState, Bots as File, Job, JobState, Link, Notify, Progress, Used, delivered, progress, used};
use ade_core::event::{Event, Record};
use ade_core::store::tail::Tail;
use ade_core::store::{SessionMeta, Store, now_ms};
use ade_core::wake::Reaction;
use serde_json::{Value, json};

use super::{Bots, report, state};
use crate::ipc::{self, Sessions};

/// Between two looks while a job runs.
const POLL: Duration = Duration::from_secs(1);
/// Between two looks while none does; a change wakes the engine at once.
const REST: Duration = Duration::from_secs(60);
/// Looks in a row without a running turn after which a job that reads as working was cut off.
const LOST_AFTER: u32 = 3;
const GO_ON: &str = "Agent was closed while you worked on this. Go on where you stopped. Check first what is already done: do not repeat a message, a comment or a commit.";

pub fn start(app: &AppHandle) -> Result<(), String> {
    let app = app.clone();
    // A yes whose action the last run of the app did not finish is never done a second time.
    let bots = state(&app);
    if bots.load()?.approvals.iter().any(|approval| approval.verdict != ade_core::bots::Verdict::Open && approval.outcome.is_empty()) {
        bots.change(&app, |bots| {
            for approval in bots.approvals.iter_mut().filter(|approval| approval.verdict != ade_core::bots::Verdict::Open && approval.outcome.is_empty()) {
                approval.outcome = "Agent closed before this was confirmed done. Check its state on the host before you ask for it again.".into();
            }
            Ok(())
        })?;
    }
    std::thread::Builder::new()
        .name("ade-bots".into())
        .spawn(move || {
            let mut tails = Tails::new();
            loop {
                let bots = state(&app);
                let active = step(&app, &bots, &mut tails).unwrap_or_else(|error| {
                    report(&error);
                    true
                });
                let poked = bots.poked.lock().unwrap();
                // Changes come in bursts: a poke during work is seen a second later, never missed.
                let (mut poked, _) = if active { bots.wake.wait_timeout(poked, POLL).unwrap() } else { bots.wake.wait_timeout_while(poked, REST, |poked| !*poked).unwrap() };
                *poked = false;
            }
        })
        .map(drop)
        .map_err(|error| format!("the bots' engine did not start: {error}"))
}

/// What the engine read of the sessions' logs, by the job at work in each.
type Tails = HashMap<String, Tail>;

/// How many of the first `records` a job that began at record `from` needs no more. `progress` counts the cost from the
/// last price before the job, and `after` needs the last record. A job's `seq` only goes up while its log is the same.
fn unneeded(records: &[Record], from: u64) -> usize {
    let before = records.iter().position(|record| record.seq >= from).unwrap_or(records.len());
    let priced = records[..before].iter().rposition(|record| matches!(record.event, Event::Usage { cost: Some(_), .. }));
    priced.unwrap_or(before).min(records.len().saturating_sub(1))
}

fn after(records: &[Record]) -> u64 {
    records.last().map_or(0, |record| record.seq + 1)
}

pub fn next_seq(app: &AppHandle, session: &str) -> u64 {
    Sessions::look(app, session, &mut Tail::default(), |records, _| after(records)).unwrap_or(0)
}

fn running(app: &AppHandle, session: &str) -> bool {
    app.state::<Mutex<Store>>().lock().unwrap().running().contains(session)
}

/// One look at every job. True while one is at work, so the next look comes soon.
fn step(app: &AppHandle, bots: &Bots, tails: &mut Tails) -> Result<bool, String> {
    let _gate = bots.gate.lock().unwrap();
    let now = now_ms();
    let mut file = bots.load()?;
    if !file.read_only && file.look(now)? {
        bots.change(app, |bots| bots.look(now))?;
        file = bots.load()?;
    }
    if !file.read_only {
        for job in file.jobs.iter().filter(|job| file.in_chat(job)) {
            if let Err(error) = place(app, bots, &file, job) {
                finish(app, bots, &job.id, JobState::Failed, &error, Used::default())?;
            }
        }
        file = bots.load()?;
    }
    // While the bots are read only nothing new starts and nothing more is sent; what runs is still followed.
    let mut ready = Vec::new();
    if !file.read_only {
        let mut looked = file.clone();
        ready = looked.ready(now);
        if looked != file {
            bots.change(app, |bots| {
                bots.ready(now);
                Ok(())
            })?;
        }
    }
    for job in &ready {
        if let Err(error) = open(app, &file, job) {
            finish(app, bots, &job.id, JobState::Failed, &error, Used::default())?;
        }
    }
    for job in file.jobs.iter().filter(|job| at_work(job)) {
        follow(app, bots, tails, &file, job)?;
    }
    if !file.read_only {
        tell(app, bots, tails)?;
    }
    let file = bots.load()?;
    tails.retain(|id, _| file.job(id).is_ok_and(at_work));
    // A job that only waits, for its bot or for tomorrow's tokens, is looked at with the slow beat.
    Ok(!ready.is_empty() || file.jobs.iter().any(at_work))
}

fn at_work(job: &Job) -> bool {
    matches!(job.state, JobState::Working | JobState::Waiting)
}

/// Starts job `id` now when it may start, and returns its session. In a chat that is at work it waits for its turn.
pub fn begin(app: &AppHandle, id: &str) -> Result<String, String> {
    let bots = state(app);
    let _gate = bots.gate.lock().unwrap();
    let file = bots.load()?;
    let job = file.job(id)?;
    if job.state != JobState::Queued {
        return if job.session.is_empty() { Err("The job ended before it started.".into()) } else { Ok(job.session.clone()) };
    }
    // The schedule waits for a place among the bot's jobs before it asks, but not until tomorrow for its tokens.
    let spent = || if file.spent(&job.bot, now_ms()) { Err("The bot used up what it may use in 24 hours.".to_string()) } else { Ok(()) };
    let start = || {
        file.writable()?;
        spent()?;
        if file.in_chat(job) {
            place(app, &bots, &file, job)?;
        }
        let file = bots.load()?;
        let job = file.job(id)?;
        if file.free(job) { open(app, &file, job) } else { Ok(job.session.clone()) }
    };
    match start() {
        Ok(session) => Ok(session),
        Err(error) => {
            finish(app, &bots, id, JobState::Failed, &error, Used::default())?;
            Err(error)
        }
    }
}

fn place(app: &AppHandle, bots: &Bots, file: &File, job: &Job) -> Result<(), String> {
    let (chat, _) = chat(app, file.bot(&job.bot)?)?;
    bots.change(app, |bots| bots.place(&job.id, &chat))
}

/// Marks the session that is a bot's chat, with the bot and the project it was made for.
const CHAT: &str = "bot_chat";

fn chat_mark(bot: &Bot) -> Value {
    json!([bot.id, bot.project])
}

fn is_chat(meta: &SessionMeta, bot: &Bot) -> bool {
    meta.bot == bot.id && !meta.archived && meta.extra.get(CHAT) == Some(&chat_mark(bot))
}

/// The bot's one lasting conversation, and whether it was made now: the first time, and after the user archived it, gave
/// it away or moved the bot to another project. The caller holds `Bots::gate`, or two could be made.
pub fn chat(app: &AppHandle, bot: &Bot) -> Result<(String, bool), String> {
    let store = app.state::<Mutex<Store>>();
    let kept = store.lock().unwrap().sessions().into_iter().filter(|meta| is_chat(meta, bot)).max_by_key(|meta| meta.updated);
    if let Some(meta) = kept {
        return Ok((meta.id, false));
    }
    let id = format!("b{}", ipc::new_id());
    make_session(app, bot, &id, Place::default(), &bot.name, &[])?;
    let mut store = store.lock().unwrap();
    let mut meta = store.session(&id).ok_or("The bot's chat was not kept.")?;
    meta.extra.insert(CHAT.into(), chat_mark(bot));
    store.save_session(meta)?;
    Ok((id, true))
}

/// The job's session, made when it has none. Its id comes from the job, so a start that was cut off in between finds
/// the session it made.
fn open(app: &AppHandle, file: &File, job: &Job) -> Result<String, String> {
    let bots = state(app);
    let bot = file.bot(&job.bot)?;
    let known = |id: &str| app.state::<Mutex<Store>>().lock().unwrap().session(id).is_some();
    let owner = |id: &str| app.state::<Mutex<Store>>().lock().unwrap().session(id).map(|meta| meta.bot);
    // A group conversation and a look for work go on in a new session when the last one is gone or belongs to someone
    // else now, a look also when the user archived it or works in it, whose turn would lose the tools a look does not get.
    let gone = |id: &str| (job.look && running(app, id)) || app.state::<Mutex<Store>>().lock().unwrap().session(id).is_none_or(|meta| meta.bot != bot.id || (job.look && meta.archived));
    let anew = job.session.is_empty() || ((job.look || !job.room.is_empty()) && gone(&job.session));
    let session = if anew {
        let id = session_id(&job.id, &bot.id);
        if !known(&id) {
            let beside = match job.about.as_str() {
                "" => None,
                about => Some(app.state::<Mutex<Store>>().lock().unwrap().session(about).ok_or("The thread it is about was deleted.")?),
            };
            // A look changes nothing, so it makes no worktree either.
            let bot = &Bot { worktree: bot.worktree && !job.look, ..bot.clone() };
            make_session(app, bot, &id, Place { project: &job.project, worktree: job.worktree, beside: beside.as_ref() }, &job.title, &job.links)?;
        }
        id
    } else {
        match owner(&job.session) {
            Some(owner) if owner == bot.id => job.session.clone(),
            // The tools a session gets are its own bot's: a job there would work with another one's rights.
            Some(_) => return Err(format!("The thread it was to go on in does not belong to {}. Give it to the bot first, or choose a new thread.", bot.name)),
            None => return Err("Its thread was deleted.".into()),
        }
    };
    let seq = next_seq(app, &session);
    bots.change(app, |bots| bots.started(&job.id, &session, seq, now_ms()))?;
    Ok(session)
}

fn session_id(job: &str, bot: &str) -> String {
    format!("b-{job}-{bot}").chars().map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '-' }).collect()
}

/// Where a session works.
#[derive(Default)]
pub struct Place<'a> {
    /// Empty for the bot's own.
    pub project: &'a str,
    /// In a new worktree, whatever the bot's own setting says.
    pub worktree: bool,
    /// In this session's folder, over the others.
    pub beside: Option<&'a SessionMeta>,
}

/// A session of `bot` under `id`: beside another one, in `project`, in the bot's own project, or in a folder only
/// this bot works in.
pub fn make_session(app: &AppHandle, bot: &Bot, id: &str, place: Place, title: &str, links: &[Link]) -> Result<(), String> {
    super::check_command(bot)?;
    if bot.state != BotState::Active {
        return Err(format!("{} is not active. Resume it first.", bot.name));
    }
    let Place { project, worktree, beside } = place;
    let project = beside.map_or(if project.is_empty() { bot.project.as_str() } else { project }, |beside| &beside.cwd);
    let worktree = beside.is_none() && (worktree || (bot.worktree && !project.is_empty() && ade_core::workspace::repo_of(Path::new(project)).is_ok()));
    if !project.is_empty() && !Path::new(project).is_dir() {
        return Err(format!("{project} is not a folder on this computer."));
    }
    let command = if bot.command.is_empty() { super::default_command() } else { bot.command.clone() };
    {
        // The bot's model and mode start its agent before a first prompt could be refused.
        let store = app.state::<Mutex<Store>>();
        let store = store.lock().unwrap();
        crate::environments::require_local_host(&store.root)?;
        crate::providers::require_enabled(&store, &command, beside.map_or(project, SessionMeta::project))?;
    }
    let mut meta = if worktree {
        if project.is_empty() {
            return Err("A worktree needs a project. Choose one for the bot or for this job.".into());
        }
        crate::shell::task::block_on(ipc::worktree_session(app, project.to_string(), id.to_string(), command.clone()))?;
        app.state::<Mutex<Store>>().lock().unwrap().session(id).ok_or("The worktree's thread was not kept.")?
    } else if project.is_empty() {
        let root = app.state::<Mutex<Store>>().lock().unwrap().root.clone();
        let home = root.join("bots").join("home").join(&bot.id);
        std::fs::create_dir_all(&home).map_err(|error| format!("Cannot create {}: {error}", home.display()))?;
        SessionMeta { id: id.into(), cwd: home.to_string_lossy().into_owned(), project: ade_core::workspace::scratch_root(&root).to_string_lossy().into_owned(), ..SessionMeta::default() }
    } else {
        let of = beside.map(|beside| beside.project.clone()).unwrap_or_default();
        SessionMeta { id: id.into(), cwd: project.into(), project: of, ..SessionMeta::default() }
    };
    meta.command = command;
    (meta.bot, meta.account, meta.updated) = (bot.id.clone(), bot.account.clone(), now_ms());
    meta.extra.insert(UNSET.into(), true.into());
    meta.title = if title.is_empty() { meta.title } else { title.into() };
    for link in links {
        let link = (link.kind.clone(), link.number);
        if !meta.links.contains(&link) {
            meta.links.push(link);
        }
    }
    app.state::<Mutex<Store>>().lock().unwrap().save_session(meta)
}

/// A session made for a bot whose agent was not put on the bot's settings yet.
const UNSET: &str = "bot_unset";
/// The mode an agent only reads in. It keeps a look for work from changing anything, also with full access.
const READS_ONLY: &str = "plan";

/// Puts the session's agent on the bot's model, and a new session's also on its thinking level and permission mode: the
/// user may have changed the pickers of one that ran before.
pub async fn settle(app: &AppHandle, session: &str, bot: &Bot) -> Result<(), String> {
    let fresh = app.state::<Mutex<Store>>().lock().unwrap().session(session).is_some_and(|meta| meta.extra.get(UNSET) == Some(&true.into()));
    // The model first: the levels are its own.
    for (category, value, wanted) in [("model", &bot.model, true), ("thought_level", &bot.effort, fresh), ("mode", &bot.mode, fresh)] {
        if wanted && !value.is_empty() {
            ipc::choose(app.clone(), session.into(), &bot.id, category, value.clone()).await?;
        }
    }
    if fresh {
        let store = app.state::<Mutex<Store>>();
        let mut store = store.lock().unwrap();
        // Another bot's session has its own settings to get yet.
        if let Some(mut meta) = store.session(session).filter(|meta| meta.bot == bot.id) {
            // Said, not left out: the store keeps a field that a save does not name.
            meta.extra.insert(UNSET.into(), false.into());
            store.save_session(meta)?;
        }
    }
    Ok(())
}

/// A system notification that opens `session`, when the bot may send one and no window of Agent is in front.
/// `needed`: the work waits for the user or failed.
pub fn notify(app: &AppHandle, bot: &Bot, needed: bool, session: &str, text: &str) {
    let wanted = match bot.notify {
        Notify::All => true,
        Notify::Needed => needed,
        Notify::None => false,
    };
    if wanted && !crate::os::in_front(app) {
        let text: String = text.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(240).collect();
        crate::os::notify_bot(app, session, &bot.name, &text).unwrap_or_else(|error| report(&error));
    }
}

/// Sends what the job is to be told, once nothing else runs in its session.
fn send(app: &AppHandle, bots: &Bots, bot: &Bot, job: &Job) {
    if !bots.sending.lock().unwrap().insert(job.id.clone()) {
        return;
    }
    let author = super::Author { bot: bot.clone(), session: job.session.clone(), job: Some(job.id.clone()), owner: bot.id.clone() };
    let (app, id, session, text, look) = (app.clone(), job.id.clone(), job.session.clone(), job.next.clone(), job.look);
    crate::shell::task::spawn(async move {
        let sent = async {
            settle(&app, &session, &author.bot).await?;
            if look {
                let limited = ipc::choose(app.clone(), session.clone(), &author.bot.id, "mode", READS_ONLY.into()).await;
                limited.map_err(|error| format!("A bot looks for work on its own only in its agent's plan mode, so that it changes nothing. {error}"))?;
            }
            ipc::send_as(app.clone(), session.clone(), text, Vec::new(), Some(author)).await
        }
        .await;
        let _ = crate::shell::task::spawn_blocking(move || {
            let bots = state(&app);
            if let Err(error) = sent {
                let _gate = bots.gate.lock().unwrap();
                // The user's own turn was quicker: the job is told after it.
                let job = bots.load().ok().and_then(|file| file.job(&id).ok().cloned()).unwrap_or_default();
                let unsent = !job.next.is_empty() && Sessions::look(&app, &session, &mut Tail::default(), |records, _| delivered(records, job.seq, &job.next).is_none()).unwrap_or(true);
                if unsent
                    && !running(&app, &session)
                    && let Err(error) = finish(&app, &bots, &id, JobState::Failed, &error, Used::default())
                {
                    report(&error);
                }
            }
            bots.sending.lock().unwrap().remove(&id);
            bots.poke();
        })
        .await;
    });
}

fn follow(app: &AppHandle, bots: &Bots, tails: &mut Tails, file: &File, job: &Job) -> Result<(), String> {
    let now = now_ms();
    // Before the records: a turn that ends in between would look unsent and be sent again.
    let sending = bots.sending.lock().unwrap().contains(&job.id);
    let busy = sending || running(app, &job.session);
    let tail = tails.entry(job.id.clone()).or_default();
    let looked = Sessions::look(app, &job.session, tail, |records, _| {
        // Until its own message shows, whatever else was said there is the user's.
        let from = if job.next.is_empty() { Some(job.seq) } else { delivered(records, job.seq, &job.next) };
        let seen = from.map_or(Progress::Unsent, |from| progress(records, from));
        (from, seen, used(records, from.unwrap_or(job.seq)), after(records))
    });
    let Ok((from, seen, spent, seq)) = looked else {
        return finish(app, bots, &job.id, JobState::Failed, "Its thread was deleted.", Used::default());
    };
    tail.drop_first(unneeded(&tail.records, job.seq));
    // The turn's last records arrive a moment after it stopped: only a few looks in a row say it was cut off.
    let lost = {
        let mut idle = bots.idle.lock().unwrap();
        if busy || !matches!(seen, Progress::Working | Progress::Waiting) {
            idle.remove(&job.id);
            false
        } else {
            let looks = idle.entry(job.id.clone()).or_default();
            *looks += 1;
            *looks >= LOST_AFTER
        }
    };
    if let Some(from) = from.filter(|_| !job.next.is_empty()) {
        bots.change(app, |bots| bots.sent(&job.id, from))?;
    }
    match seen {
        _ if lost => cut(app, bots, job, seq, spent),
        Progress::Unsent if busy || file.read_only => Ok(()),
        // Sent and gone: the conversation was rewound past it.
        Progress::Unsent if job.next.is_empty() => finish(app, bots, &job.id, JobState::Cancelled, "The conversation was taken back to before this job.", Used::default()),
        Progress::Unsent => {
            match file.bot(&job.bot) {
                Ok(bot) if bot.state == BotState::Active => send(app, bots, bot, job),
                // A paused bot goes on once it is resumed.
                Ok(_) => {}
                Err(error) => return finish(app, bots, &job.id, JobState::Failed, &error, Used::default()),
            }
            Ok(())
        }
        Progress::Working | Progress::Waiting => {
            let waits = seen == Progress::Waiting;
            if waits == (job.state == JobState::Waiting) {
                return Ok(());
            }
            bots.change(app, |bots| bots.waiting(&job.id, waits, now))?;
            if waits && let Ok(bot) = file.bot(&job.bot) {
                notify(app, bot, true, &job.session, &format!("Asks you: {}", job.title));
            }
            Ok(())
        }
        Progress::Ended { .. } if busy => Ok(()),
        Progress::Ended { cut: true, .. } => cut(app, bots, job, seq, spent),
        Progress::Ended { state: JobState::Done, report, used, .. } => {
            if job.state == JobState::Waiting {
                bots.change(app, |bots| bots.waiting(&job.id, false, now))?;
            }
            if bots.load()?.held(&job.id) || watched(app, &job.session) {
                return Ok(());
            }
            finish(app, bots, &job.id, JobState::Done, &report, used)
        }
        Progress::Ended { state, report, used, .. } => finish(app, bots, &job.id, state, &report, used),
    }
}

/// A pull request watch still wakes the session: its job is not over while CI and reviews are out.
fn watched(app: &AppHandle, session: &str) -> bool {
    let root = app.state::<Mutex<Store>>().lock().unwrap().root.clone();
    crate::forge::watching(&root, session)
}

fn cut(app: &AppHandle, bots: &Bots, job: &Job, seq: u64, used: Used) -> Result<(), String> {
    bots.idle.lock().unwrap().remove(&job.id);
    let ended = bots.change(app, |bots| {
        bots.cut(&job.id, GO_ON, seq, used, now_ms())?;
        Ok(bots.job(&job.id)?.state.ended())
    })?;
    if ended {
        tell_task(app, &bots.load()?, &job.id);
    }
    Ok(())
}

/// Ends the job, stops what is over its request's limit, and tells the schedule when the job is one of its runs.
fn finish(app: &AppHandle, bots: &Bots, id: &str, state: JobState, text: &str, used: Used) -> Result<(), String> {
    let text = ade_core::log::redact(text);
    let (ended, sessions) = bots.change(app, |bots| {
        let open: Vec<(String, String)> = bots.jobs.iter().filter(|job| !job.state.ended()).map(|job| (job.id.clone(), job.session.clone())).collect();
        bots.finish(id, state, &text, used, now_ms())?;
        // Nobody waits any more for what a failed captain handed on.
        if state != JobState::Done {
            bots.cancel(id, now_ms())?;
        }
        let ended: Vec<(String, String)> = open.into_iter().filter(|(id, _)| bots.job(id).is_ok_and(|job| job.state.ended())).collect();
        let sessions: Vec<String> = ended.iter().filter(|(other, _)| other != id).map(|(_, session)| session.clone()).collect();
        Ok((ended, sessions))
    })?;
    super::stop(app, &sessions);
    let file = bots.load()?;
    for (id, _) in ended {
        tell_task(app, &file, &id);
    }
    // The parts of a request speak through its report.
    if let Ok(job) = file.job(id)
        && job.parent.is_empty()
        && job.state != JobState::Cancelled
        // A look for work speaks through what it suggests.
        && !(job.look && job.state == JobState::Done)
        && let Ok(bot) = file.bot(&job.bot)
    {
        let failed = job.state == JobState::Failed;
        notify(app, bot, failed, &job.session, &format!("{}: {}", if failed { "Failed" } else { "Done" }, job.title));
        if let Err(error) = tell_chat(app, bot, job) {
            report(&error);
        }
    }
    Ok(())
}

/// How much of a report the chat gets; the rest is in the job's session.
const MAX_TOLD: usize = 1_500;

/// Leaves the report of work done apart in the bot's chat. Its agent reads it with the next prompt, so it costs no turn.
fn tell_chat(app: &AppHandle, bot: &Bot, job: &Job) -> Result<(), String> {
    if job.look || !job.room.is_empty() || job.session.is_empty() || bot.state != BotState::Active {
        return Ok(());
    }
    let (chat, _) = chat(app, bot)?;
    if chat == job.session {
        return Ok(());
    }
    let store = app.state::<Mutex<Store>>();
    let store = store.lock().unwrap();
    ipc::wake_up(app, &store, &chat, "report", told(job), Reaction::Context)
}

fn told(job: &Job) -> String {
    let how = if job.state == JobState::Failed { "Failed" } else { "Done" };
    let title = job.title.split_whitespace().collect::<Vec<_>>().join(" ");
    let report: String = job.report.chars().take(MAX_TOLD).collect();
    format!("{how}: {title}\nade://session/{}\n\n{report}", job.session)
}

/// Cancels the job with every job below it, stops their turns, and tells the schedule when one of them is its run.
pub fn cancel(app: &AppHandle, id: &str) -> Result<(), String> {
    let bots = state(app);
    let (ended, sessions) = bots.change(app, |bots| {
        let open: Vec<String> = bots.jobs.iter().filter(|job| !job.state.ended()).map(|job| job.id.clone()).collect();
        let sessions = bots.cancel(id, now_ms())?;
        Ok((open.into_iter().filter(|id| bots.job(id).is_ok_and(|job| job.state.ended())).collect::<Vec<_>>(), sessions))
    })?;
    super::stop(app, &sessions);
    let file = bots.load()?;
    for id in &ended {
        tell_task(app, &file, id);
    }
    Ok(())
}

fn tell_task(app: &AppHandle, file: &File, id: &str) {
    let Ok(job) = file.job(id) else { return };
    let error = (job.state != JobState::Done).then(|| job.report.clone());
    app.state::<crate::automations::Automations>().job_ended(app, id, !job.report.trim().is_empty(), error);
}

/// Gives the captains their parts' reports and every job the user's decisions, once each and between turns.
fn tell(app: &AppHandle, bots: &Bots, tails: &mut Tails) -> Result<(), String> {
    let file = bots.load()?;
    let mut news: Vec<(String, String, u64, Used)> = Vec::new();
    let mut looked = file.clone();
    let reports = looked.reports();
    for job in file.jobs.iter().filter(|job| at_work(job) && job.next.is_empty()) {
        let report = reports.iter().find(|(id, _)| *id == job.id).map(|(_, text)| text.clone());
        let verdicts = looked.verdicts(&job.id);
        let text: Vec<String> = report.into_iter().chain(verdicts).collect();
        if text.is_empty() || running(app, &job.session) || bots.sending.lock().unwrap().contains(&job.id) {
            continue;
        }
        let tail = tails.entry(job.id.clone()).or_default();
        let Ok((seen, seq)) = Sessions::look(app, &job.session, tail, |records, _| (progress(records, job.seq), after(records))) else { continue };
        let Progress::Ended { used, cut: false, .. } = seen else { continue };
        news.push((job.id.clone(), text.join("\n\n"), seq, used));
    }
    if news.is_empty() {
        return Ok(());
    }
    bots.change(app, |bots| {
        // Marked and queued in one write: a restart in between tells it neither twice nor never.
        for (id, text, seq, used) in news {
            if let Some(captain) = bots.jobs.iter_mut().find(|job| job.id == id) {
                captain.reported |= reports.iter().any(|(told, _)| *told == id);
            }
            bots.verdicts(&id);
            bots.send(&id, &text, seq, used, now_ms())?;
        }
        Ok(())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bots_chat_lasts_until_it_is_archived_given_away_or_the_bot_moves() {
        let bot = Bot { id: "a".into(), project: "/p".into(), ..Bot::default() };
        let mut chat = SessionMeta { bot: "a".into(), ..SessionMeta::default() };
        assert!(!is_chat(&chat, &bot), "a session of a job is no chat");
        chat.extra.insert(CHAT.into(), chat_mark(&bot));
        assert!(is_chat(&chat, &bot));
        assert!(!is_chat(&SessionMeta { archived: true, ..chat.clone() }, &bot));
        assert!(!is_chat(&SessionMeta { bot: "b".into(), ..chat.clone() }, &Bot { id: "b".into(), ..bot.clone() }));
        assert!(!is_chat(&chat, &Bot { project: "/q".into(), ..bot }));
    }

    #[test]
    fn the_chat_is_told_a_short_report_with_its_session() {
        let job = Job { title: "Fix\nit".into(), session: "s-1".into(), state: JobState::Done, report: "x".repeat(9_000), ..Job::default() };
        let told = told(&job);
        assert!(told.starts_with("Done: Fix it\nade://session/s-1\n\nx"), "{told}");
        assert!(told.len() < MAX_TOLD + 100);
    }

    #[test]
    fn a_job_reads_the_same_without_the_records_it_needs_no_more() {
        let user = |text: &str| Event::User { text: text.into(), attachments: Vec::new() };
        let cost = |cost| Event::Usage { used: 1, size: 2, cost: Some(cost) };
        let end = || Event::TurnEnd { stop_reason: "end_turn".into(), tokens: None };
        let events = [user("a"), cost(1.), end(), user("b"), cost(3.), Event::TurnStart, end(), user("job"), cost(7.), Event::AgentText { text: "Done".into() }, end()];
        let records: Vec<Record> = events.into_iter().zip(0..).map(|(event, seq)| Record { seq, at: 0, event }).collect();
        let look = |records: &[Record], from| (progress(records, from), used(records, from), delivered(records, from, "job"), after(records));
        for now in 0..=records.len() {
            for from in 0..=now as u64 {
                let needed = unneeded(&records[..now], from);
                assert_eq!(look(&records[needed..now], from), look(&records[..now], from), "{now} records, a job from {from}");
                assert_eq!(look(&records[needed..], from), look(&records, from), "{now} records, a job from {from}, and what came after");
            }
        }
        assert_eq!(unneeded(&records, 7), 4);
    }
}
