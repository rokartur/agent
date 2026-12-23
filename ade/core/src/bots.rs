//! Bots: lasting profiles that own sessions, what they remember, and the jobs a captain hands to its team. All of it
//! is one file, `bots/bots.json` under the app's data; a session only carries its bot's id (`SessionMeta::bot`), so a
//! session without one is untouched and a deleted panel loses nothing.
//!
//! Nothing here starts a process or reads the clock: the window passes ids and times in and runs what `ready` returns.

pub mod analysis;
pub mod import;
pub mod plan;
pub mod routines;
pub mod shared;

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::event::{Event, Record};
use crate::store::{EditGuard, edit_turn, read_json, write_json};

/// A captain's job may hand work on once; the jobs below that may not.
pub const MAX_DEPTH: usize = 2;
/// Jobs under one root, so a captain that keeps splitting work stops.
pub const MAX_JOBS: usize = 16;
/// Tokens the jobs under one root may use together, unless the root names its own limit.
pub const DEFAULT_BUDGET: u64 = 2_000_000;
const MAX_NAME: usize = 60;
const MAX_TEXT: usize = 32_000;
/// The messages of a group conversation a bot is given with a request.
const ROOM_CONTEXT: usize = 30;
/// The actions the history keeps.
const MAX_LOG: usize = 1000;
/// The jobs the file keeps.
const MAX_KEPT: usize = 1000;
/// How often a restart may cut a job's turn before the job waits for the user.
pub const MAX_RESUMES: u32 = 3;
const HOUR: u64 = 60 * 60 * 1000;
/// What `Bot::daily_tokens` counts over.
const DAY: u64 = 24 * HOUR;
/// What one look may offer or start.
const MAX_FOUND: usize = 3;
const LOOK: &str = "Nobody asked you for anything: you look for work on your own. By your role and instructions, see what changed since your last look here and what is worth doing: your open matters, your sessions, the project, its issues and pull requests.

Only look: change nothing. Offer what is worth it with work_suggest, at most three things, the most useful first. Say in each what you would do and why, so that it can be done without this conversation. Leave out what you offered here before. You are in plan mode only to keep you from changing anything: write no plan and do not call ExitPlanMode.

When nothing is worth it, offer nothing and say so in one line.";

/// What a bot's tools may do. Merging is in none of them: it always takes the user's yes to one revision.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum Access {
    #[default]
    None,
    Read,
    Operate,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum BotState {
    #[default]
    Active,
    Paused,
    Archived,
}

/// When a bot's work makes a system notification, while no window of Agent is in front.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum Notify {
    /// A question, a request for a yes, and every job the user started that ended.
    #[default]
    All,
    /// Only what waits for the user, and a failure.
    Needed,
    None,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(default)]
pub struct Bot {
    pub id: String,
    pub name: String,
    /// The one line under the name.
    pub role: String,
    pub instructions: String,
    /// The pixel figure is drawn from this number.
    pub avatar: u32,
    /// The agent's command line for new sessions; empty for the default agent.
    pub command: Vec<String>,
    /// The agent account its sessions run under. A credential: a clone starts without it.
    pub account: String,
    /// The folder new sessions start in; empty for a bot that works without a project.
    pub project: String,
    pub access: Access,
    pub captain: bool,
    /// The bots a captain may hand work to.
    pub team: Vec<String>,
    /// The model its new sessions run, as the agent's picker names it; empty for the agent's own.
    pub model: String,
    /// How hard its new sessions think, as the agent's picker names it; empty for the agent's own.
    pub effort: String,
    /// The permission mode its new sessions run in, as the agent's picker names it. The user chose it in the bot's
    /// form, which is the yes full access needs; empty for the agent's own.
    pub mode: String,
    /// New work in a repository starts in a worktree of its own.
    pub worktree: bool,
    /// How many of its jobs run at once; 0 for no limit.
    pub at_once: u32,
    /// The tokens its jobs may use in 24 hours before the next one waits; 0 for no limit.
    pub daily_tokens: u64,
    /// The dollars its jobs may cost in 24 hours before the next one waits; 0 for no limit. It counts only what an
    /// agent prices.
    pub daily_cost: f64,
    /// Every how many hours it looks for work on its own and offers it to the user; 0 for never.
    pub look_every: u32,
    /// It starts what it finds instead of offering it.
    pub look_starts: bool,
    pub notify: Notify,
    /// The skills it is told to use when they fit.
    pub skills: Vec<String>,
    /// The groups of tools it gets (`Group`), within `access`; empty for all of them.
    pub tools: Vec<String>,
    pub computer: Computer,
    /// The panel's section; empty lists the bot right under the captains.
    pub group: String,
    pub state: BotState,
    pub created: u64,
    pub updated: u64,
    /// Fields a newer window wrote.
    #[serde(flatten)]
    #[cfg_attr(feature = "specta", specta(skip))]
    pub extra: Map<String, Value>,
}

/// What a bot works with that no other bot shares: a browser profile and a folder named after its id, and the device
/// it alone drives.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(default)]
pub struct Computer {
    /// The device host, as Settings → Devices names it; empty for this computer.
    pub host: String,
    /// A simulator, an emulator or a phone of that host; empty for none.
    pub device: String,
    /// The user took over: the bot's computer tools do nothing until it is handed back.
    pub taken: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    #[default]
    Rule,
    Fact,
    /// The steps of a task that was shown, named by `Memory::title`.
    Procedure,
    /// Something not finished yet.
    Open,
    /// Where the work stands.
    Summary,
}

/// Who else reads a memory beside the bot it belongs to.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum Scope {
    #[default]
    Private,
    /// The captain and the bots of its team.
    Team,
    /// Every bot working in `Memory::project`.
    Project,
}

/// Where a memory comes from: a record of a session, or a message of an imported conversation.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(default)]
pub struct Source {
    pub session: String,
    /// The imported conversation, when it was no session.
    pub conversation: String,
    /// The record's `seq`, or the imported message's id.
    pub message: String,
    pub quote: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(default)]
pub struct Version {
    /// Empty when the memory was removed.
    pub text: String,
    pub source: Source,
    pub at: u64,
    /// The user wrote it, so an import never replaces it.
    pub by_user: bool,
}

/// Something a bot goes by. Its last version holds; the ones before it are kept for `undo`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(default)]
pub struct Memory {
    pub id: String,
    pub bot: String,
    pub kind: Kind,
    /// Names a procedure. Empty for the others.
    pub title: String,
    pub scope: Scope,
    /// The folder a `Project` memory is for.
    pub project: String,
    pub versions: Vec<Version>,
    /// A change the bot asks for. It holds once the user accepts it.
    pub proposed: Option<Version>,
    /// The import that brought it; empty for one made here.
    pub import: String,
}

impl Memory {
    pub fn current(&self) -> Option<&Version> {
        self.versions.last().filter(|version| !version.text.is_empty())
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum JobState {
    #[default]
    Queued,
    /// The bot asks for it; nothing runs until the user accepts.
    Suggested,
    Working,
    /// Its session asked something.
    Waiting,
    Done,
    Failed,
    Cancelled,
}

impl JobState {
    pub fn ended(self) -> bool {
        matches!(self, JobState::Done | JobState::Failed | JobState::Cancelled)
    }
}

/// An issue or pull request with its repository, so equal numbers of two repositories stay apart.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct Link {
    /// `host/owner/name`, in lower case.
    pub repo: String,
    /// `issue` or `pr`.
    pub kind: String,
    pub number: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(default)]
pub struct Job {
    pub id: String,
    pub bot: String,
    /// The job that handed this one on; empty for a root, which the user started.
    pub parent: String,
    /// Jobs of the same parent that must be done first.
    pub after: Vec<String>,
    pub title: String,
    pub prompt: String,
    pub session: String,
    pub state: JobState,
    /// The result, or why it did not get to one.
    pub report: String,
    pub tokens: u64,
    /// In dollars, as far as its agent prices its requests.
    pub cost: f64,
    /// A root's token limit for itself and all jobs below it.
    pub budget: u64,
    pub links: Vec<Link>,
    /// The user's session the job is about: it works in that session's folder, may read it, and its report shows there.
    pub about: String,
    /// The sessions it may read whatever else its bot sees: those the user linked in its text, and the one another bot
    /// began it in.
    pub reads: Vec<String>,
    /// The folder it works in; empty for the bot's own.
    pub project: String,
    /// It gets a worktree of that folder's repository.
    pub worktree: bool,
    /// The user said not to merge; no approval lifts it.
    pub no_merge: bool,
    /// The bot's own look for work (`Bots::look`): its tools change nothing, and an end without a failure is no news.
    pub look: bool,
    /// The result was not looked at yet.
    pub unread: bool,
    /// The captain was told how its jobs ended, so a restart does not tell it again.
    pub reported: bool,
    /// The group conversation its result goes back to.
    pub room: String,
    /// What its session is sent next. Kept until the session's records show it, so a restart neither loses nor
    /// repeats it.
    pub next: String,
    /// The job is the session's records from this `seq` on.
    pub seq: u64,
    /// How often a restart of Agent cut its turn.
    pub resumed: u32,
    pub created: u64,
    pub updated: u64,
}

/// A message of a group conversation.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(default)]
pub struct Message {
    pub id: String,
    /// The bot that wrote it; empty for the user.
    pub author: String,
    pub text: String,
    pub attachments: Vec<String>,
    pub at: u64,
}

/// A group conversation. Its members read all of it and nothing else of each other's.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(default)]
pub struct Room {
    pub id: String,
    pub name: String,
    pub members: Vec<String>,
    // shortcut: the messages sit in bots.json, which every change rewrites; a file per room once one passes a few MB.
    pub messages: Vec<Message>,
    pub created: u64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum Verdict {
    #[default]
    Open,
    Approved,
    Refused,
}

/// A bot asks for an action only the user may allow: a merge, or one the host's own confirmation guards. The yes is
/// for `head` alone.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(default)]
pub struct Approval {
    pub id: String,
    pub bot: String,
    /// The job that goes on once this is decided; empty when none runs.
    pub job: String,
    /// The session whose folder names the repository.
    pub session: String,
    pub repo: String,
    /// `issue`, `pr`, or `git` for the repository itself.
    pub kind: String,
    pub number: u64,
    pub title: String,
    /// What it does and what it leaves.
    pub detail: String,
    /// The commit the bot read; a merge always has one.
    pub head: String,
    /// The action as its command takes it.
    pub action: Value,
    pub merge: bool,
    pub verdict: Verdict,
    /// What came of it.
    pub outcome: String,
    /// The job was told, so a restart does not tell it again.
    pub told: bool,
    pub at: u64,
}

/// One thing a bot, or the user through a bot's page, did to a session, an issue, a pull request or a page.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(default)]
pub struct Action {
    pub at: u64,
    /// Empty for the user.
    pub bot: String,
    pub session: String,
    pub job: String,
    pub tool: String,
    /// The target and the text in one line.
    pub what: String,
    /// What came of it, or the error.
    pub result: String,
    pub ok: bool,
    /// Two actions of a job with one key are the same action.
    pub key: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(default)]
pub struct Bots {
    /// Nothing changes a session, an issue or a pull request through the bots, neither a bot nor their pages.
    pub read_only: bool,
    pub bots: Vec<Bot>,
    pub memories: Vec<Memory>,
    pub jobs: Vec<Job>,
    pub rooms: Vec<Room>,
    pub approvals: Vec<Approval>,
    pub log: Vec<Action>,
    #[serde(flatten)]
    #[cfg_attr(feature = "specta", specta(skip))]
    pub extra: Map<String, Value>,
}

impl Job {
    fn add(&mut self, used: Used) {
        self.tokens += used.tokens;
        self.cost += used.cost;
    }
}

/// What a job used up.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Used {
    pub tokens: u64,
    /// In dollars.
    pub cost: f64,
}

impl From<u64> for Used {
    fn from(tokens: u64) -> Used {
        Used { tokens, cost: 0. }
    }
}

/// What a job's session has done since the job began, by its records alone.
#[derive(Clone, Debug, PartialEq)]
pub enum Progress {
    /// Nothing was sent yet.
    Unsent,
    Working,
    /// A question or a permission waits for the user.
    Waiting,
    Ended {
        state: JobState,
        report: String,
        used: Used,
        /// The app closed during the turn: the job can go on.
        cut: bool,
    },
}

pub fn progress(records: &[Record], from: u64) -> Progress {
    followed(records, from).0
}

/// What the turns from record `from` on used up, one that was cut off included.
pub fn used(records: &[Record], from: u64) -> Used {
    followed(records, from).1
}

/// The record from `from` on that sent `text`: a turn the user started meanwhile is not the job's.
pub fn delivered(records: &[Record], from: u64, text: &str) -> Option<u64> {
    // A record keeps a very long text cut.
    let Event::User { text, .. } = crate::event::bound(Event::User { text: text.into(), attachments: Vec::new() }) else { return None };
    records.iter().find(|record| record.seq >= from && matches!(&record.event, Event::User { text: sent, .. } if *sent == text)).map(|record| record.seq)
}

/// The sessions `text` links to, as `ade://session/<id>`.
pub fn linked(text: &str) -> Vec<String> {
    let id = |rest: &str| rest.chars().take_while(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_')).collect::<String>();
    let mut ids: Vec<String> = text.split("ade://session/").skip(1).map(id).filter(|id| !id.is_empty()).collect();
    ids.sort();
    ids.dedup();
    ids
}

/// Whether two names are one to a mention, which is read without regard to case.
fn same_name(one: &str, other: &str) -> bool {
    one.to_lowercase() == other.to_lowercase()
}

fn followed(records: &[Record], from: u64) -> (Progress, Used) {
    let mut now = Progress::Unsent;
    let (mut open, mut report, mut error, mut used): (Vec<&Value>, String, String, Used) = (Vec::new(), String::new(), String::new(), Used::default());
    // An agent says what the session cost so far, and may count from zero again after a restart.
    let mut priced = 0.;
    for record in records {
        if let Event::Usage { cost: Some(cost), .. } = record.event {
            if record.seq >= from {
                used.cost += if cost < priced { cost } else { cost - priced };
            }
            priced = cost;
        }
        if record.seq < from {
            continue;
        }
        match &record.event {
            Event::User { .. } => {
                now = Progress::Working;
                (report, error) = (String::new(), String::new());
                open.clear();
            }
            // What the agent says before its last tool call is not the result.
            Event::ToolCall { .. } => report.clear(),
            Event::AgentText { text } => report.push_str(text),
            Event::Error { text } => error.clone_from(text),
            Event::Question { request, .. } | Event::Permission { request, .. } => open.push(request),
            Event::Answered { request, .. } => open.retain(|asked| *asked != request),
            Event::TurnEnd { stop_reason, tokens } if now != Progress::Unsent => {
                used.tokens += tokens.as_ref().map_or(0, |tokens| tokens.read() + tokens.output);
                let state = match stop_reason.as_str() {
                    "cancelled" | "canceled" => JobState::Cancelled,
                    "error" | "aborted" => JobState::Failed,
                    _ => JobState::Done,
                };
                let report = match state {
                    JobState::Done => report.trim().to_string(),
                    JobState::Cancelled => "The turn was stopped.".into(),
                    _ if error.is_empty() => "The turn did not finish. Open the session to see why.".into(),
                    _ => error.clone(),
                };
                now = Progress::Ended { state, report, used, cut: stop_reason == "aborted" };
            }
            _ => {}
        }
    }
    (if now == Progress::Working && !open.is_empty() { Progress::Waiting } else { now }, used)
}

pub fn path(root: &Path) -> PathBuf {
    root.join("bots").join("bots.json")
}

pub fn load(root: &Path) -> Result<Bots, String> {
    Ok(read_json(&path(root))?.unwrap_or_default())
}

/// Changes the file under its lock. A change that fails writes nothing.
pub fn change<T>(root: &Path, change: impl FnOnce(&mut Bots) -> Result<T, String>) -> Result<T, String> {
    let _guard = turn(root)?;
    let mut bots = load(root)?;
    let result = change(&mut bots)?;
    write_json(&path(root), &serde_json::to_value(&bots).map_err(|error| error.to_string())?)?;
    Ok(result)
}

/// Does `work` while the file cannot change, so no job starts or goes on meanwhile. `work` must not change the file.
pub fn hold<T>(root: &Path, work: impl FnOnce(&Bots) -> Result<T, String>) -> Result<T, String> {
    let _guard = turn(root)?;
    work(&load(root)?)
}

fn turn(root: &Path) -> Result<EditGuard, String> {
    let path = path(root);
    let dir = path.parent().expect("bots.json is in a folder");
    std::fs::create_dir_all(dir).map_err(|error| format!("Cannot create {}: {error}", dir.display()))?;
    edit_turn(&path)
}

impl Bots {
    pub fn bot(&self, id: &str) -> Result<&Bot, String> {
        self.bots.iter().find(|bot| bot.id == id).ok_or_else(|| "The bot no longer exists.".to_string())
    }

    fn bot_mut(&mut self, id: &str) -> Result<&mut Bot, String> {
        self.bots.iter_mut().find(|bot| bot.id == id).ok_or_else(|| "The bot no longer exists.".to_string())
    }

    pub fn job(&self, id: &str) -> Result<&Job, String> {
        self.jobs.iter().find(|job| job.id == id).ok_or_else(|| "The job no longer exists.".to_string())
    }

    fn job_mut(&mut self, id: &str) -> Result<&mut Job, String> {
        self.jobs.iter_mut().find(|job| job.id == id).ok_or_else(|| "The job no longer exists.".to_string())
    }

    /// Adds `bot`, or replaces the one with its id.
    pub fn save(&mut self, mut bot: Bot, now: u64) -> Result<(), String> {
        bot.name = bot.name.trim().to_string();
        if bot.name.is_empty() || bot.name.chars().count() > MAX_NAME {
            return Err(format!("Name the bot in 1 to {MAX_NAME} characters."));
        }
        if bot.instructions.chars().count() > MAX_TEXT {
            return Err(format!("Instructions take at most {MAX_TEXT} characters."));
        }
        if self.bots.iter().any(|other| other.id != bot.id && same_name(&other.name, &bot.name)) {
            return Err(format!("There is already a bot named {}. A mention must reach one bot.", bot.name));
        }
        if let Some(gone) = bot.team.iter().find(|member| **member == bot.id || self.bot(member).is_err()) {
            return Err(format!("{gone} cannot be on this team."));
        }
        self.own_device(&bot)?;
        bot.updated = now;
        match self.bots.iter_mut().find(|saved| saved.id == bot.id) {
            Some(saved) => *saved = bot,
            None => self.bots.push(Bot { created: now, ..bot }),
        }
        Ok(())
    }

    fn own_device(&self, bot: &Bot) -> Result<(), String> {
        let same = |other: &Computer| !bot.computer.device.is_empty() && (&other.host, &other.device) == (&bot.computer.host, &bot.computer.device);
        match self.bots.iter().find(|other| other.id != bot.id && other.state != BotState::Archived && same(&other.computer)) {
            Some(other) => Err(format!("{} already works on this device. Every bot has a device of its own.", other.name)),
            None => Ok(()),
        }
    }

    /// `base`, or `base` with a number behind it, that no bot has and that is not too long for one.
    pub(crate) fn free_name(&self, base: &str, suffix: &str) -> String {
        (1..)
            .map(|n| {
                let end = if n == 1 { suffix.to_string() } else { format!("{suffix} {n}") };
                let start: String = base.chars().take(MAX_NAME - end.chars().count()).collect();
                format!("{}{end}", start.trim_end())
            })
            .find(|name| !self.bots.iter().any(|bot| same_name(&bot.name, name)))
            .expect("one of endless names is free")
    }

    /// A copy with the profile and its own memories, without the account, the permission mode, any access and work of its
    /// own until the user grants them.
    pub fn clone_bot(&mut self, id: &str, new_id: &str, now: u64) -> Result<(), String> {
        let from = self.bot(id)?.clone();
        let name = self.free_name(&from.name, " copy");
        let copy = Bot {
            id: new_id.into(),
            name,
            account: String::new(),
            access: Access::None,
            mode: String::new(),
            look_every: 0,
            look_starts: false,
            computer: Computer::default(),
            state: BotState::Active,
            extra: Map::new(),
            ..from
        };
        self.save(copy, now)?;
        let memories: Vec<Memory> = self.memories.iter().filter(|memory| memory.bot == id && memory.current().is_some()).cloned().collect();
        for (index, memory) in memories.into_iter().enumerate() {
            let versions = memory.versions.last().cloned().into_iter().collect();
            self.memories.push(Memory { id: format!("{new_id}-{index}"), bot: new_id.into(), versions, proposed: None, import: String::new(), ..memory });
        }
        Ok(())
    }

    /// Pausing or archiving keeps the bot's sessions, memories and jobs, and cancels the jobs that did not start.
    pub fn set_state(&mut self, id: &str, state: BotState, now: u64) -> Result<(), String> {
        let bot = self.bot(id)?;
        if bot.state == BotState::Archived && state != BotState::Archived {
            // Another bot may have been given its device meanwhile.
            self.own_device(bot)?;
        }
        let bot = self.bot_mut(id)?;
        (bot.state, bot.updated) = (state, now);
        if state != BotState::Archived {
            return Ok(());
        }
        for job in self.jobs.iter_mut().filter(|job| job.bot == id && job.state == JobState::Queued) {
            end(job, JobState::Cancelled, "The bot was archived.", now);
        }
        Ok(())
    }

    /// The bots a message names as `@name`, longest name first so `@content studio` is not `@content`.
    pub fn mentions(&self, text: &str) -> Vec<String> {
        let text = text.to_lowercase();
        let mut named: Vec<(String, &Bot)> = self.bots.iter().filter(|bot| bot.state == BotState::Active).map(|bot| (format!("@{}", bot.name.to_lowercase()), bot)).collect();
        named.sort_by_key(|(name, _)| std::cmp::Reverse(name.len()));
        let mut found: Vec<(usize, String)> = Vec::new();
        let mut taken: Vec<std::ops::Range<usize>> = Vec::new();
        for (name, bot) in named {
            for (at, _) in text.match_indices(&name) {
                let end = at + name.len();
                let before = text[..at].chars().next_back().is_none_or(|c| !c.is_alphanumeric());
                let after = text[end..].chars().next().is_none_or(|c| !c.is_alphanumeric() && c != '-' && c != '_');
                if before && after && !taken.iter().any(|range| range.contains(&at)) {
                    taken.push(at..end);
                    found.push((at, bot.id.clone()));
                }
            }
        }
        found.sort();
        let mut ids: Vec<String> = Vec::new();
        for (_, id) in found {
            if !ids.contains(&id) {
                ids.push(id);
            }
        }
        ids
    }

    fn same_team(&self, one: &str, other: &str) -> bool {
        self.bots.iter().any(|bot| bot.captain && [one, other].iter().all(|id| bot.id == **id || bot.team.iter().any(|member| member == id)))
    }

    /// The memories `bot` goes by in `project`, its own first. Another bot's private ones are never among them.
    pub fn memories_for(&self, bot: &str, project: &str) -> Vec<&Memory> {
        let reads = |memory: &&Memory| match memory.scope {
            Scope::Project => !project.is_empty() && memory.project == project,
            Scope::Private => memory.bot == bot,
            Scope::Team => memory.bot == bot || self.same_team(bot, &memory.bot),
        };
        let mut memories: Vec<&Memory> = self.memories.iter().filter(|memory| memory.current().is_some()).filter(reads).collect();
        memories.sort_by_key(|memory| memory.bot != bot);
        memories
    }

    /// What a session of `bot` is told before its first prompt, and again after the text changed.
    pub fn brief(&self, bot: &str, project: &str) -> Result<String, String> {
        let bot = self.bot(bot)?;
        let mut text = format!("You are {}, a bot in Agent.", bot.name);
        if !bot.role.is_empty() {
            text.push_str(&format!(" Your role: {}.", bot.role.trim_end_matches('.')));
        }
        if !bot.instructions.trim().is_empty() {
            text.push_str(&format!("\n\n# Instructions\n\n{}", bot.instructions.trim()));
        }
        if !bot.skills.is_empty() {
            text.push_str(&format!("\n\nUse these skills when they fit: {}.", bot.skills.join(", ")));
        }
        let memories = self.memories_for(&bot.id, project);
        let parts: [(&str, &[Kind]); 3] = [
            ("# What you go by\n\nThis replaces any earlier list. When asked where one comes from, name its source.", &[Kind::Rule, Kind::Fact, Kind::Procedure]),
            ("# Where the work stands", &[Kind::Summary]),
            ("# Open matters", &[Kind::Open]),
        ];
        for (heading, kinds) in parts {
            let mut memories = memories.iter().filter(|memory| kinds.contains(&memory.kind)).peekable();
            if memories.peek().is_none() {
                continue;
            }
            text.push_str(&format!("\n\n{heading}\n"));
            for memory in memories {
                let version = memory.current().expect("only memories that hold are listed");
                let title = if memory.title.is_empty() { String::new() } else { format!("Procedure \"{}\": ", memory.title) };
                text.push_str(&format!("\n- [{}] {title}{}", memory.id, version.text.replace('\n', "\n  ")));
                let Source { session, conversation, message, .. } = &version.source;
                match (session.is_empty(), conversation.is_empty()) {
                    (false, _) => text.push_str(&format!(" (source: ade://session/{session} message {message})")),
                    (true, false) => text.push_str(&format!(" (source: imported conversation {conversation}, message {message})")),
                    (true, true) => {}
                }
            }
        }
        if bot.captain {
            text.push_str("\n\n# Your team\n\nSplit the work, hand the parts on with the bot tools, and answer with one report that links every session.\n");
            for member in bot.team.iter().filter_map(|id| self.bot(id).ok()).filter(|member| member.state == BotState::Active) {
                text.push_str(&format!("\n- {} ({}): {}", member.name, member.id, member.role));
            }
        }
        Ok(text)
    }

    /// Writes a new version of memory `id`, or a new memory. An empty text removes it; `undo` brings it back.
    pub fn remember(&mut self, memory: Memory, version: Version) -> Result<(), String> {
        self.bot(&memory.bot)?;
        if version.text.chars().count() > MAX_TEXT {
            return Err(format!("A memory takes at most {MAX_TEXT} characters."));
        }
        if memory.scope == Scope::Project && memory.project.is_empty() {
            return Err("Choose the project this memory is for.".into());
        }
        match self.memories.iter_mut().find(|saved| saved.id == memory.id) {
            Some(saved) if saved.bot != memory.bot => return Err("This memory belongs to another bot.".into()),
            Some(saved) => {
                (saved.scope, saved.project, saved.proposed) = (memory.scope, memory.project, None);
                if !memory.title.trim().is_empty() {
                    saved.title = memory.title;
                }
                saved.versions.push(version);
            }
            None => self.memories.push(Memory { versions: vec![version], proposed: None, ..memory }),
        }
        Ok(())
    }

    /// A change the bot asks for: nothing holds until `decide`.
    pub fn propose(&mut self, memory: Memory, version: Version) -> Result<(), String> {
        self.bot(&memory.bot)?;
        if version.text.trim().is_empty() || version.text.chars().count() > MAX_TEXT {
            return Err(format!("A proposal takes 1 to {MAX_TEXT} characters."));
        }
        match self.memories.iter_mut().find(|saved| saved.id == memory.id) {
            Some(saved) if saved.bot != memory.bot => return Err("This memory belongs to another bot.".into()),
            Some(saved) => saved.proposed = Some(version),
            None => self.memories.push(Memory { versions: Vec::new(), proposed: Some(version), ..memory }),
        }
        Ok(())
    }

    pub fn decide(&mut self, id: &str, accept: bool) -> Result<(), String> {
        let memory = self.memories.iter_mut().find(|memory| memory.id == id).ok_or("The memory no longer exists.")?;
        let version = memory.proposed.take().ok_or("There is no change to decide on.")?;
        if accept {
            memory.versions.push(version);
        }
        self.memories.retain(|memory| !memory.versions.is_empty() || memory.proposed.is_some());
        Ok(())
    }

    /// The version before the last one holds again, as a version of its own, so an undo can be undone.
    pub fn undo(&mut self, id: &str, now: u64) -> Result<(), String> {
        let memory = self.memories.iter_mut().find(|memory| memory.id == id).ok_or("The memory no longer exists.")?;
        let before = memory.versions.iter().rev().nth(1).cloned().ok_or("This memory has no earlier version.")?;
        memory.versions.push(Version { at: now, ..before });
        Ok(())
    }

    /// Makes a job of the turn that already runs in a session, so what the bot hands on or asks for there comes back
    /// to it. `job.seq` is the turn's first record.
    pub fn adopt(&mut self, job: Job, now: u64) -> Result<(), String> {
        let (id, session, seq) = (job.id.clone(), job.session.clone(), job.seq);
        // A turn that follows a job, as one a watch started, is not freer than the job was.
        let no_merge = job.no_merge || self.jobs.iter().rev().find(|before| before.session == session).is_some_and(|before| before.no_merge);
        self.add_job(Job { no_merge, ..job }, now)?;
        let job = self.job_mut(&id)?;
        (job.state, job.session, job.seq) = (JobState::Working, session, seq);
        Ok(())
    }

    /// What the user decided on the job's requests and the job does not know yet, once.
    pub fn verdicts(&mut self, job: &str) -> Option<String> {
        let mut text = String::new();
        for approval in self.approvals.iter_mut().filter(|approval| approval.job == job && approval.verdict != Verdict::Open && !approval.told) {
            // Still being done: it is told with its outcome.
            if approval.outcome.is_empty() {
                continue;
            }
            approval.told = true;
            let word = if approval.verdict == Verdict::Approved { "approved" } else { "refused" };
            text.push_str(&format!("- {}: {word}. {}\n", approval.title, approval.outcome));
        }
        (!text.is_empty()).then(|| format!("The user decided on what you asked for:\n\n{text}\nGo on from here. Do not ask for the same thing again."))
    }

    fn root_of(&self, job: &Job) -> String {
        let mut root = job;
        while let Ok(parent) = self.job(&root.parent) {
            root = parent;
        }
        root.id.clone()
    }

    fn family(&self, root: &str) -> Vec<&Job> {
        self.jobs.iter().filter(|job| self.root_of(job) == root).collect()
    }

    /// Queues a job. One with a parent must stay on the parent's team and inside the root's limits.
    /// An id that is taken is an event delivered again: it is refused and runs nothing twice.
    pub fn add_job(&mut self, mut job: Job, now: u64) -> Result<(), String> {
        if self.job(&job.id).is_ok() {
            return Err("This request was already taken.".into());
        }
        let bot = self.bot(&job.bot)?;
        if bot.state != BotState::Active {
            return Err(format!("{} is not active. Resume it first.", bot.name));
        }
        if job.prompt.trim().is_empty() {
            return Err("Say what the job is.".into());
        }
        if job.parent.is_empty() {
            job.budget = if job.budget == 0 { DEFAULT_BUDGET } else { job.budget };
        } else {
            let parent = self.job(&job.parent)?;
            if parent.state.ended() {
                return Err("The job this belongs to has ended.".into());
            }
            let captain = self.bot(&parent.bot)?;
            if !captain.captain || !captain.team.contains(&job.bot) {
                return Err(format!("{} is not on the team of {}.", bot.name, captain.name));
            }
            let mut above = vec![parent];
            while let Ok(next) = self.job(&above[above.len() - 1].parent) {
                above.push(next);
            }
            if above.iter().any(|job_above| job_above.bot == job.bot) {
                return Err(format!("{} already works on this above you. A job cannot go round in a circle.", bot.name));
            }
            if above.len() > MAX_DEPTH {
                return Err(format!("Work is handed on at most {MAX_DEPTH} times."));
            }
            let root = above[above.len() - 1];
            let family = self.family(&root.id);
            if family.len() > MAX_JOBS {
                return Err(format!("One request runs at most {MAX_JOBS} jobs."));
            }
            if family.iter().map(|job| job.tokens).sum::<u64>() >= root.budget {
                return Err("The request used up its token limit.".into());
            }
            if let Some(gone) = job.after.iter().find(|id| !self.jobs.iter().any(|other| other.id == **id && other.parent == job.parent)) {
                return Err(format!("{gone} is not a job of the same request."));
            }
            // What the user forbade for the request holds for every part of it.
            job.no_merge |= parent.no_merge;
            let parent = job.parent.clone();
            self.job_mut(&parent)?.reported = false;
        }
        (job.state, job.created, job.updated) = (JobState::Queued, now, now);
        self.jobs.push(job);
        self.prune();
        Ok(())
    }

    /// Drops the oldest requests that ended and were read, with their parts, past `MAX_KEPT` jobs.
    fn prune(&mut self) {
        while self.jobs.len() > MAX_KEPT {
            let over = |root: &&Job| root.parent.is_empty() && self.family(&root.id).iter().all(|job| job.state.ended() && !job.unread);
            let Some(root) = self.jobs.iter().find(over).map(|job| job.id.clone()) else { return };
            let gone: Vec<String> = self.family(&root).iter().map(|job| job.id.clone()).collect();
            self.jobs.retain(|job| !gone.contains(&job.id));
        }
    }

    /// Queues a look for work for every bot that is due one, in the conversation of its last look. True when it queued any.
    pub fn look(&mut self, now: u64) -> Result<bool, String> {
        let mut due = Vec::new();
        for bot in self.bots.iter().filter(|bot| bot.look_every > 0 && bot.state == BotState::Active && !self.spent(&bot.id, now)) {
            let own = || self.jobs.iter().filter(|job| job.bot == bot.id);
            // While it works, or the user has a suggestion or a failure to see to, another look only costs.
            if own().any(|job| !job.state.ended() || (job.state == JobState::Failed && job.unread)) {
                continue;
            }
            let last = own().rfind(|job| job.look);
            if last.is_none_or(|last| last.created + u64::from(bot.look_every) * HOUR <= now) {
                // What it read of another project must not lead to work in this one.
                let session = last.filter(|last| last.project == bot.project).map(|last| last.session.clone()).unwrap_or_default();
                due.push((bot.id.clone(), bot.project.clone(), session));
            }
        }
        for (bot, project, session) in &due {
            let job = Job {
                id: format!("look-{bot}-{now}"),
                bot: bot.clone(),
                title: "Look for work".into(),
                prompt: LOOK.into(),
                project: project.clone(),
                session: session.clone(),
                look: true,
                ..Job::default()
            };
            self.add_job(job, now)?;
        }
        Ok(!due.is_empty())
    }

    /// The jobs to start now. One whose dependency did not get done fails here instead of waiting for ever.
    pub fn ready(&mut self, now: u64) -> Vec<Job> {
        loop {
            let lost: Vec<(String, String)> = self
                .jobs
                .iter()
                .filter(|job| job.state == JobState::Queued)
                .filter_map(|job| {
                    let after = self.jobs.iter().find(|other| job.after.contains(&other.id) && matches!(other.state, JobState::Failed | JobState::Cancelled))?;
                    Some((job.id.clone(), format!("It waited for \"{}\", which did not finish.", after.title)))
                })
                .collect();
            if lost.is_empty() {
                break;
            }
            for (id, why) in lost {
                end(self.job_mut(&id).expect("listed from the same jobs"), JobState::Failed, &why, now);
            }
        }
        let done = |id: &String| self.job(id).is_ok_and(|job| job.state == JobState::Done);
        let active = |id: &str| self.bot(id).is_ok_and(|bot| bot.state == BotState::Active);
        // One conversation of a bot takes one request at a time.
        let free =
            |job: &Job| job.session.is_empty() || !self.jobs.iter().any(|other| other.id != job.id && other.session == job.session && matches!(other.state, JobState::Working | JobState::Waiting));
        let mut next: Vec<Job> = Vec::new();
        for job in self.jobs.iter().filter(|job| job.state == JobState::Queued && active(&job.bot) && job.after.iter().all(done) && free(job)) {
            let limit = self.bot(&job.bot).map_or(0, |bot| bot.at_once as usize);
            let full = limit > 0 && self.at_work(&job.bot) + next.iter().filter(|other| other.bot == job.bot).count() >= limit;
            if !full && !self.spent(&job.bot, now) && (job.session.is_empty() || !next.iter().any(|other| other.session == job.session)) {
                next.push(job.clone());
            }
        }
        next
    }

    /// Whether the bot has as many jobs at work as it may.
    pub fn full(&self, bot: &str) -> bool {
        let limit = self.bot(bot).map_or(0, |bot| bot.at_once as usize);
        limit > 0 && self.at_work(bot) >= limit
    }

    fn at_work(&self, bot: &str) -> usize {
        self.jobs.iter().filter(|job| job.bot == bot && matches!(job.state, JobState::Working | JobState::Waiting)).count()
    }

    /// Whether the bot's jobs used up its tokens or its money for the last 24 hours. What runs goes on; the next one
    /// waits.
    pub fn spent(&self, bot: &str, now: u64) -> bool {
        let Ok(limits) = self.bot(bot) else { return false };
        let of_the_day = || self.jobs.iter().filter(|job| job.bot == bot && job.updated + DAY > now);
        (limits.daily_tokens > 0 && of_the_day().map(|job| job.tokens).sum::<u64>() >= limits.daily_tokens)
            || (limits.daily_cost > 0. && of_the_day().map(|job| job.cost).sum::<f64>() >= limits.daily_cost)
    }

    /// The job goes on in `session`, whose next record is `seq`. False when it had started, so a second start does
    /// nothing.
    pub fn started(&mut self, id: &str, session: &str, seq: u64, now: u64) -> Result<bool, String> {
        let job = self.job_mut(id)?;
        if job.state != JobState::Queued {
            return Ok(false);
        }
        (job.state, job.session, job.updated) = (JobState::Working, session.into(), now);
        let about = if job.about.is_empty() {
            String::new()
        } else {
            format!(
                "The user asks you about ade://session/{0}, in whose folder you work. Read it with session_read and its diff with session_changes before you answer. The answer is shown in that session: start with what matters to its reader.\n\n",
                job.about
            )
        };
        (job.next, job.seq) = (format!("{about}{}", job.prompt), seq);
        Ok(true)
    }

    /// The job's session is to be sent `text` as its record `seq`; what it used up to there is `used`.
    pub fn send(&mut self, id: &str, text: &str, seq: u64, used: impl Into<Used>, now: u64) -> Result<(), String> {
        let job = self.job_mut(id)?;
        (job.next, job.seq, job.updated) = (text.into(), seq, now);
        job.add(used.into());
        Ok(())
    }

    /// The session's record `seq` is what was sent; the job is the records from there on.
    pub fn sent(&mut self, id: &str, seq: u64) -> Result<(), String> {
        let job = self.job_mut(id)?;
        job.next.clear();
        job.seq = seq;
        Ok(())
    }

    /// The job that runs in `session`.
    pub fn job_of(&self, session: &str) -> Option<&Job> {
        self.jobs.iter().rev().find(|job| job.session == session && !job.state.ended())
    }

    /// Whether the user asked the bot that works in `session` about session `other`, linked it there, or handed over work
    /// begun in it: it may read that one then, whatever else it may see.
    pub fn asked_about(&self, session: &str, other: &str) -> bool {
        !other.is_empty() && self.jobs.iter().any(|job| job.session == session && (job.about == other || job.reads.iter().any(|read| read == other)))
    }

    /// Whether `bot` may read `session`, which belongs to `owner`: its own, one it handed on, or one of no bot.
    pub fn reads(&self, bot: &str, session: &str, owner: &str) -> bool {
        let handed = |job: &Job| {
            let mut above = job;
            while let Ok(parent) = self.job(&above.parent) {
                if parent.bot == bot {
                    return true;
                }
                above = parent;
            }
            false
        };
        owner.is_empty() || owner == bot || self.jobs.iter().any(|job| job.session == session && handed(job))
    }

    /// The job's session asks something, or goes on after an answer.
    pub fn waiting(&mut self, id: &str, waits: bool, now: u64) -> Result<(), String> {
        let job = self.job_mut(id)?;
        if !job.state.ended() {
            (job.state, job.updated) = (if waits { JobState::Waiting } else { JobState::Working }, now);
        }
        Ok(())
    }

    /// Ends the job once; a later word about it changes nothing. A request over its limit stops with all its jobs.
    pub fn finish(&mut self, id: &str, state: JobState, report: &str, used: impl Into<Used>, now: u64) -> Result<(), String> {
        let job = self.job_mut(id)?;
        if job.state.ended() {
            return Ok(());
        }
        job.add(used.into());
        end(job, state, report, now);
        let (room, message) = (job.room.clone(), Message { id: job.id.clone(), author: job.bot.clone(), text: job.report.clone(), attachments: Vec::new(), at: now });
        if let Some(room) = self.rooms.iter_mut().find(|other| other.id == room) {
            room.messages.push(message);
        }
        let root = self.root_of(self.job(id)?);
        let limit = self.job(&root)?.budget;
        if self.family(&root).iter().map(|job| job.tokens).sum::<u64>() >= limit {
            self.stop(&root, "The request used up its token limit.", JobState::Failed, now);
        }
        Ok(())
    }

    /// Ends the job and every job below it. Returns the sessions whose turn must stop.
    pub fn cancel(&mut self, id: &str, now: u64) -> Result<Vec<String>, String> {
        self.job(id)?;
        Ok(self.stop(id, "Cancelled.", JobState::Cancelled, now))
    }

    fn stop(&mut self, id: &str, why: &str, state: JobState, now: u64) -> Vec<String> {
        let mut below = vec![id.to_string()];
        let mut next = 0;
        while next < below.len() {
            let parent = below[next].clone();
            below.extend(self.jobs.iter().filter(|job| job.parent == parent).map(|job| job.id.clone()));
            next += 1;
        }
        let mut sessions = Vec::new();
        for job in self.jobs.iter_mut().filter(|job| below.contains(&job.id) && !job.state.ended()) {
            if !job.session.is_empty() {
                sessions.push(job.session.clone());
            }
            end(job, state, why, now);
        }
        sessions
    }

    /// The bot asks for work of its own; nothing runs until `accept`.
    pub fn suggest(&mut self, job: Job, now: u64) -> Result<(), String> {
        let id = job.id.clone();
        self.add_job(job, now)?;
        let job = self.job_mut(&id)?;
        (job.state, job.unread) = (JobState::Suggested, true);
        Ok(())
    }

    /// What look `look` found: offered to the user, or started when the bot may do that. True when it was started.
    pub fn found(&mut self, look: &str, job: Job, now: u64) -> Result<bool, String> {
        let ids = (1..=MAX_FOUND).map(|n| format!("{look}-{n}"));
        let id = ids.into_iter().find(|id| self.job(id).is_err()).ok_or_else(|| format!("You offered {MAX_FOUND} things already. End your turn."))?;
        let starts = self.bot(&job.bot)?.look_starts;
        let job = Job { id, ..job };
        if starts {
            self.add_job(job, now)?
        } else {
            self.suggest(job, now)?
        }
        Ok(starts)
    }

    pub fn accept(&mut self, id: &str, yes: bool, now: u64) -> Result<(), String> {
        let job = self.job_mut(id)?;
        if job.state != JobState::Suggested {
            return Err("This was already decided.".into());
        }
        (job.state, job.unread, job.updated) = (if yes { JobState::Queued } else { JobState::Cancelled }, false, now);
        Ok(())
    }

    /// A failed or cancelled job goes on in its session with `text`; one that has none starts over.
    pub fn resume(&mut self, id: &str, text: &str, seq: u64, now: u64) -> Result<(), String> {
        let job = self.job(id)?;
        if !matches!(job.state, JobState::Failed | JobState::Cancelled) {
            return Err("Only a job that failed or was cancelled can go on.".into());
        }
        if self.bot(&job.bot)?.state != BotState::Active {
            return Err("The job's bot is not active. Resume it first.".into());
        }
        if self.job(&job.parent).is_ok_and(|parent| parent.state.ended()) {
            return Err("The job this belongs to has ended.".into());
        }
        let root = self.root_of(job);
        if self.family(&root).iter().map(|job| job.tokens).sum::<u64>() >= self.job(&root)?.budget {
            return Err("The request used up its token limit. Start a new one.".into());
        }
        let parent = job.parent.clone();
        if let Ok(parent) = self.job_mut(&parent) {
            parent.reported = false;
        }
        let job = self.job_mut(id)?;
        (job.unread, job.updated, job.resumed) = (false, now, 0);
        job.report.clear();
        if job.session.is_empty() {
            job.state = JobState::Queued;
        } else {
            (job.state, job.next, job.seq) = (JobState::Working, text.into(), seq);
        }
        Ok(())
    }

    /// A restart cut the job's turn: it goes on, or fails once that happened `MAX_RESUMES` times. What the cut turn used
    /// up counts either way.
    pub fn cut(&mut self, id: &str, text: &str, seq: u64, used: impl Into<Used>, now: u64) -> Result<(), String> {
        let job = self.job_mut(id)?;
        job.add(used.into());
        if job.resumed >= MAX_RESUMES {
            end(job, JobState::Failed, "Agent closed during this job several times. Resume it when you are ready.", now);
            return Ok(());
        }
        job.resumed += 1;
        (job.state, job.next, job.seq, job.updated) = (JobState::Working, text.into(), seq, now);
        Ok(())
    }

    /// Hands a job to another bot, which starts a session of its own with the first one to read. Returns the session
    /// whose turn must stop. The first bot's session keeps its history.
    pub fn hand_over(&mut self, id: &str, bot: &str, now: u64) -> Result<Option<String>, String> {
        let to = self.bot(bot)?;
        if to.state != BotState::Active {
            return Err(format!("{} is not active. Resume it first.", to.name));
        }
        let job = self.job(id)?;
        if job.state.ended() {
            return Err("The job has ended.".into());
        }
        if job.bot == bot {
            return Err(format!("{} already has this job.", to.name));
        }
        if let Ok(parent) = self.job(&job.parent)
            && !self.bot(&parent.bot)?.team.iter().any(|member| member == bot)
        {
            return Err(format!("{} is not on the team this job belongs to.", to.name));
        }
        if self.jobs.iter().any(|part| part.parent == id && !part.state.ended()) {
            return Err("Its parts still run. Wait for them or cancel them first.".into());
        }
        let job = self.job_mut(id)?;
        let from = std::mem::take(&mut job.session);
        (job.bot, job.updated) = (bot.into(), now);
        job.next.clear();
        if from.is_empty() {
            return Ok(None);
        }
        job.reads.push(from.clone());
        job.prompt = format!("{}\n\nAnother bot began this in ade://session/{from}. Go on from there; do not repeat what is done.", job.prompt);
        job.state = JobState::Queued;
        Ok(Some(from))
    }

    pub fn read(&mut self, id: &str) -> Result<(), String> {
        self.job_mut(id)?.unread = false;
        Ok(())
    }

    /// Whether `bot` may use a tool of `group` that changes something (`operate`) or only reads.
    pub fn allows(&self, bot: &str, group: &str, operate: bool) -> Result<(), String> {
        let bot = self.bot(bot)?;
        if bot.state != BotState::Active {
            return Err("The user paused this bot. Stop and wait.".into());
        }
        let needed = if operate { Access::Operate } else { Access::Read };
        if bot.access < needed || !(bot.tools.is_empty() || bot.tools.iter().any(|tool| tool == group)) {
            let what = if operate { "change" } else { "read" };
            return Err(format!("The user has not allowed this bot to {what} {group}. Say what you need and why."));
        }
        if operate { self.writable() } else { Ok(()) }
    }

    /// The same for a bot and for the user's own buttons on a bot's page.
    pub fn writable(&self) -> Result<(), String> {
        if self.read_only { Err("Bots are read only. Turn that off in Settings → Bots to change anything.".into()) } else { Ok(()) }
    }

    /// The action that `key` names, when this job already did it.
    pub fn done_before(&self, job: &str, key: &str) -> Option<&Action> {
        self.log.iter().rev().find(|action| action.ok && !job.is_empty() && action.job == job && action.key == key)
    }

    pub fn note(&mut self, action: Action) {
        self.log.push(action);
        let extra = self.log.len().saturating_sub(MAX_LOG);
        self.log.drain(..extra);
    }

    /// The jobs an issue or a pull request of one repository was given to, newest first.
    pub fn jobs_on(&self, link: &Link) -> Vec<&Job> {
        self.jobs.iter().rev().filter(|job| job.links.contains(link)).collect()
    }

    pub fn link(&mut self, id: &str, link: Link) -> Result<(), String> {
        let job = self.job_mut(id)?;
        if !job.links.contains(&link) {
            job.links.push(link);
        }
        Ok(())
    }

    /// Whether the job goes on although its turn ended: its parts or the user's decision are due.
    pub fn held(&self, id: &str) -> bool {
        self.has_open_parts(id) || self.approvals.iter().any(|approval| approval.job == id && (approval.verdict == Verdict::Open || !approval.told))
    }

    /// Whether the job still has parts at work, or parts its captain was not told about.
    pub fn has_open_parts(&self, id: &str) -> bool {
        let mut parts = self.jobs.iter().filter(|part| part.parent == id).peekable();
        parts.peek().is_some() && (parts.any(|part| !part.state.ended()) || !self.job(id).is_ok_and(|job| job.reported))
    }

    /// The captains' jobs whose own jobs have all ended, with the report for each, given once.
    pub fn reports(&mut self) -> Vec<(String, String)> {
        let due: Vec<String> = self
            .jobs
            .iter()
            .filter(|job| !job.reported && !job.state.ended() && !job.session.is_empty())
            .filter(|job| {
                let mut parts = self.jobs.iter().filter(|part| part.parent == job.id).peekable();
                parts.peek().is_some() && parts.all(|part| part.state.ended())
            })
            .map(|job| job.id.clone())
            .collect();
        due.into_iter()
            .map(|id| {
                let mut text = "Every job you handed on has ended. Answer the user with one report.\n".to_string();
                for part in self.jobs.iter().filter(|part| part.parent == id) {
                    let name = self.bot(&part.bot).map_or("a deleted bot", |bot| &bot.name);
                    let how = match part.state {
                        JobState::Done => "done",
                        JobState::Cancelled => "cancelled",
                        _ => "failed",
                    };
                    text.push_str(&format!("\n## {} ({name}): {how}\nade://session/{}\n\n{}\n", part.title, part.session, part.report));
                }
                self.job_mut(&id).expect("listed from the same jobs").reported = true;
                (id, text)
            })
            .collect()
    }

    pub fn save_room(&mut self, room: Room, now: u64) -> Result<(), String> {
        let name = room.name.trim().to_string();
        if name.is_empty() || name.chars().count() > MAX_NAME {
            return Err(format!("Name the conversation in 1 to {MAX_NAME} characters."));
        }
        if room.members.is_empty() {
            return Err("Choose at least one bot.".into());
        }
        for member in &room.members {
            self.bot(member)?;
        }
        match self.rooms.iter_mut().find(|saved| saved.id == room.id) {
            Some(saved) => (saved.name, saved.members) = (name, room.members),
            None => self.rooms.push(Room { name, messages: Vec::new(), created: now, ..room }),
        }
        Ok(())
    }

    /// Adds the user's message and one job for each member it names, or for the captain when it names none.
    pub fn post(&mut self, room: &str, message: Message, now: u64) -> Result<(), String> {
        if message.text.trim().is_empty() {
            return Err("Write a message first.".into());
        }
        let at = self.rooms.iter().position(|other| other.id == room).ok_or("The conversation no longer exists.")?;
        let members = self.rooms[at].members.clone();
        let mut asked: Vec<String> = self.mentions(&message.text).into_iter().filter(|id| members.contains(id)).collect();
        if asked.is_empty() {
            let works = |id: &&String| self.bot(id).is_ok_and(|bot| bot.state == BotState::Active);
            let first = members.iter().filter(works).find(|id| self.bot(id).is_ok_and(|bot| bot.captain)).or_else(|| members.iter().find(works));
            asked.push(first.ok_or("No bot of this conversation is active.")?.clone());
        }
        let (id, text) = (message.id.clone(), message.text.clone());
        let reads = linked(&text);
        self.rooms[at].messages.push(message);
        for bot in asked {
            let prompt = self.room_prompt(at, &bot);
            // The bot goes on where it was in this conversation.
            let session = self.jobs.iter().rev().find(|job| job.room == room && job.bot == bot).map(|job| job.session.clone()).unwrap_or_default();
            let title = text.lines().next().unwrap_or_default().chars().take(80).collect();
            self.add_job(Job { id: format!("{id}-{bot}"), bot, title, prompt, session, reads: reads.clone(), room: room.into(), ..Job::default() }, now)?;
        }
        Ok(())
    }

    /// The messages since the bot last wrote, with their authors.
    fn room_prompt(&self, at: usize, bot: &str) -> String {
        let room = &self.rooms[at];
        let name = |id: &str| if id.is_empty() { "The user" } else { self.bot(id).map_or("A deleted bot", |bot| &bot.name) };
        let since = room.messages.iter().rposition(|message| message.author == bot).map_or(0, |last| last + 1);
        let shown = &room.messages[since.max(room.messages.len().saturating_sub(ROOM_CONTEXT))..];
        let members: Vec<&str> = room.members.iter().map(|id| name(id)).collect();
        let mut text = format!("Group conversation \"{}\" with {}. All of them read what you answer.\n", room.name, members.join(", "));
        for message in shown {
            text.push_str(&format!("\n{}: {}\n", name(&message.author), message.text));
            for file in &message.attachments {
                text.push_str(&format!("Attached: {file}\n"));
            }
        }
        text.push_str("\nThe last message asks you. Answer it.");
        text
    }

    /// Asks the user to allow one action. An older open request for the same target is replaced.
    pub fn ask(&mut self, approval: Approval) -> Result<(), String> {
        if approval.merge {
            if self.jobs.iter().any(|job| job.no_merge && !job.state.ended() && (job.id == approval.job || job.session == approval.session)) {
                return Err("The user said not to merge. Leave the pull request open and report.".into());
            }
            if approval.head.is_empty() {
                return Err("The pull request's revision is unknown, so nobody can approve it.".into());
            }
        }
        let target = |approval: &Approval| (approval.repo.clone(), approval.kind.clone(), approval.number, approval.action["type"].clone());
        self.approvals.retain(|other| other.verdict != Verdict::Open || target(other) != target(&approval));
        self.approvals.push(approval);
        Ok(())
    }

    /// Takes the user's decision, once. The caller does the action on `head` of what it returns and on nothing newer.
    pub fn decide_approval(&mut self, id: &str, yes: bool) -> Result<Approval, String> {
        self.writable()?;
        let approval = self.approvals.iter_mut().find(|approval| approval.id == id).ok_or("The request no longer exists.")?;
        if approval.verdict != Verdict::Open {
            return Err("This was already decided.".into());
        }
        approval.verdict = if yes { Verdict::Approved } else { Verdict::Refused };
        Ok(approval.clone())
    }

    pub fn outcome(&mut self, id: &str, outcome: &str) {
        if let Some(approval) = self.approvals.iter_mut().find(|approval| approval.id == id) {
            approval.outcome = outcome.into();
        }
    }
}

fn end(job: &mut Job, state: JobState, report: &str, now: u64) {
    (job.state, job.report, job.updated, job.unread) = (state, report.to_string(), now, !job.look || state == JobState::Failed);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bot(id: &str) -> Bot {
        Bot { id: id.into(), name: id.into(), role: format!("{id} work"), ..Bot::default() }
    }

    /// `otto` leads `ana` and `ben`; `ben` leads `cy`; `dan` is on no team.
    fn team() -> Bots {
        let mut bots = Bots::default();
        for id in ["ana", "cy", "dan"] {
            bots.save(bot(id), 1).unwrap();
        }
        bots.save(Bot { captain: true, team: vec!["cy".into()], ..bot("ben") }, 1).unwrap();
        bots.save(Bot { captain: true, team: vec!["ana".into(), "ben".into()], ..bot("otto") }, 1).unwrap();
        bots
    }

    fn job(id: &str, bot: &str, parent: &str) -> Job {
        Job { id: id.into(), bot: bot.into(), parent: parent.into(), title: id.into(), prompt: "do it".into(), ..Job::default() }
    }

    fn memory(id: &str, bot: &str, scope: Scope) -> Memory {
        Memory { id: id.into(), bot: bot.into(), scope, ..Memory::default() }
    }

    fn says(text: &str, message: &str) -> Version {
        Version { text: text.into(), source: Source { session: "s1".into(), message: message.into(), ..Source::default() }, ..Version::default() }
    }

    #[test]
    fn a_failed_change_writes_nothing_and_a_newer_windows_fields_stay() {
        let dir = std::env::temp_dir().join(format!("ade-bots-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        change(&dir, |bots| bots.save(bot("ana"), 1)).unwrap();
        let mut raw: Value = read_json(&path(&dir)).unwrap().unwrap();
        raw["bots"][0]["voice"] = "alto".into();
        write_json(&path(&dir), &raw).unwrap();
        change(&dir, |bots| bots.save(bot("ben"), 2)).unwrap();
        let failed: Result<(), String> = change(&dir, |bots| {
            bots.bots.clear();
            Err("no".into())
        });
        assert!(failed.is_err());
        let bots = load(&dir).unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(bots.bots.len(), 2);
        assert_eq!(bots.bot("ana").unwrap().extra["voice"], "alto");
    }

    #[test]
    fn a_change_waits_while_the_file_is_held() {
        let dir = std::env::temp_dir().join(format!("ade-bots-held-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::thread::scope(|scope| {
            hold(&dir, |bots| {
                assert!(bots.bots.is_empty());
                let writer = scope.spawn(|| change(&dir, |bots| bots.save(bot("ana"), 1)).unwrap());
                std::thread::sleep(std::time::Duration::from_millis(100));
                assert!(!writer.is_finished() && load(&dir)?.bots.is_empty());
                Ok(())
            })
            .unwrap();
        });
        let saved = load(&dir).unwrap().bots.len();
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(saved, 1);
    }

    #[test]
    fn changes_from_several_threads_take_turns_and_none_is_lost() {
        let dir = std::env::temp_dir().join(format!("ade-bots-turns-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::thread::scope(|scope| {
            for thread in 0..4 {
                let dir = &dir;
                scope.spawn(move || {
                    for n in 0..10 {
                        change(dir, |bots| bots.save(bot(&format!("bot{thread}x{n}")), 1)).unwrap();
                    }
                });
            }
        });
        let saved = load(&dir).unwrap().bots.len();
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(saved, 40);
    }

    #[test]
    fn a_clone_gets_no_credentials_and_an_archived_bot_keeps_its_history() {
        let mut bots = team();
        bots.save(Bot { account: "work".into(), access: Access::Operate, instructions: "Be brief.".into(), ..bot("ana") }, 2).unwrap();
        bots.remember(memory("m", "ana", Scope::Private), says("Use metric units", "3")).unwrap();
        bots.clone_bot("ana", "ana2", 3).unwrap();
        let copy = bots.bot("ana2").unwrap();
        assert_eq!((copy.name.as_str(), copy.account.as_str(), copy.access, copy.instructions.as_str()), ("ana copy", "", Access::None, "Be brief."));
        assert_eq!(bots.memories_for("ana2", "").len(), 1);
        bots.add_job(job("j", "ana", ""), 4).unwrap();
        bots.set_state("ana", BotState::Archived, 5).unwrap();
        assert_eq!(bots.job("j").unwrap().state, JobState::Cancelled);
        assert_eq!(bots.memories_for("ana", "").len(), 1);
        assert!(bots.add_job(job("k", "ana", ""), 6).is_err());
    }

    #[test]
    fn a_mention_reaches_the_longest_name_once() {
        let mut bots = team();
        bots.save(Bot { name: "ana studio".into(), ..bot("studio") }, 1).unwrap();
        assert_eq!(bots.mentions("@Ben, ask @ana studio, then @ben"), ["ben", "studio"]);
        assert_eq!(bots.mentions("@ana."), ["ana"]);
        assert!(bots.mentions("mail@ana.com is no mention, @anabel neither").is_empty());
        assert!(bots.save(Bot { id: "x".into(), name: "ANA".into(), ..Bot::default() }, 1).is_err());
    }

    #[test]
    fn a_corrected_memory_names_its_source_and_undo_brings_the_old_one_back() {
        let mut bots = team();
        bots.remember(memory("m", "ana", Scope::Private), says("Report on Mondays", "4")).unwrap();
        bots.remember(memory("m", "ana", Scope::Private), says("Report on Fridays", "9")).unwrap();
        let brief = bots.brief("ana", "").unwrap();
        assert!(brief.contains("Report on Fridays (source: ade://session/s1 message 9)") && !brief.contains("Mondays"), "{brief}");
        bots.undo("m", 5).unwrap();
        let brief = bots.brief("ana", "").unwrap();
        assert!(brief.contains("Report on Mondays (source: ade://session/s1 message 4)") && !brief.contains("Fridays"), "{brief}");
        bots.remember(memory("m", "ana", Scope::Private), says("", "")).unwrap();
        assert!(!bots.brief("ana", "").unwrap().contains("Report on"));
    }

    #[test]
    fn a_proposal_holds_only_once_accepted() {
        let mut bots = team();
        bots.propose(memory("m", "ana", Scope::Private), says("Skip weekends", "2")).unwrap();
        assert!(!bots.brief("ana", "").unwrap().contains("Skip weekends"));
        assert!(bots.propose(memory("m", "ben", Scope::Private), says("Mine now", "2")).is_err());
        bots.decide("m", true).unwrap();
        assert!(bots.brief("ana", "").unwrap().contains("Skip weekends"));
        bots.propose(memory("n", "ana", Scope::Private), says("Never mind", "3")).unwrap();
        bots.decide("n", false).unwrap();
        assert_eq!(bots.memories.len(), 1);
    }

    #[test]
    fn private_team_and_project_memories_reach_only_their_readers() {
        let mut bots = team();
        bots.remember(memory("own", "ana", Scope::Private), says("own", "1")).unwrap();
        bots.remember(memory("team", "ana", Scope::Team), says("team", "1")).unwrap();
        bots.remember(Memory { project: "/p".into(), ..memory("project", "ana", Scope::Project) }, says("project", "1")).unwrap();
        let ids = |bot: &str, project: &str| bots.memories_for(bot, project).iter().map(|memory| memory.id.clone()).collect::<Vec<_>>();
        assert_eq!(ids("ana", "/p"), ["own", "team", "project"]);
        assert_eq!(ids("ben", ""), ["team"]);
        assert_eq!(ids("dan", "/p"), ["project"]);
        assert!(ids("dan", "").is_empty() && ids("cy", "/q").is_empty());
    }

    #[test]
    fn a_captain_gets_one_report_with_links_after_its_parallel_jobs() {
        let mut bots = team();
        bots.add_job(job("root", "otto", ""), 1).unwrap();
        assert!(bots.started("root", "s-root", 0, 1).unwrap());
        bots.add_job(job("build", "ana", "root"), 2).unwrap();
        bots.add_job(job("check", "ben", "root"), 2).unwrap();
        bots.add_job(Job { after: vec!["build".into(), "check".into()], ..job("ship", "ana", "root") }, 2).unwrap();
        assert_eq!(bots.ready(3).iter().map(|job| job.id.as_str()).collect::<Vec<_>>(), ["build", "check"]);
        bots.started("build", "s-build", 0, 3).unwrap();
        assert!(!bots.started("build", "s-twice", 0, 3).unwrap(), "a job starts once");
        bots.started("check", "s-check", 0, 3).unwrap();
        bots.finish("build", JobState::Done, "Built.", 10, 4).unwrap();
        assert!(bots.ready(4).is_empty() && bots.reports().is_empty());
        bots.finish("check", JobState::Done, "Checked.", 10, 5).unwrap();
        assert_eq!(bots.ready(5)[0].id, "ship");
        bots.started("ship", "s-ship", 0, 5).unwrap();
        bots.finish("ship", JobState::Done, "Shipped.", 10, 6).unwrap();
        let reports = bots.reports();
        assert_eq!((reports.len(), reports[0].0.as_str()), (1, "root"));
        for part in ["ade://session/s-build", "ade://session/s-check", "ade://session/s-ship", "Checked."] {
            assert!(reports[0].1.contains(part), "{part}");
        }
        assert!(bots.reports().is_empty(), "a report is given once");
    }

    #[test]
    fn a_failed_part_ends_what_waited_for_it_and_a_cancel_reaches_every_part() {
        let mut bots = team();
        bots.add_job(job("root", "otto", ""), 1).unwrap();
        bots.started("root", "s-root", 0, 1).unwrap();
        bots.add_job(job("a", "ana", "root"), 1).unwrap();
        bots.add_job(Job { after: vec!["a".into()], ..job("b", "ben", "root") }, 1).unwrap();
        bots.add_job(Job { after: vec!["b".into()], ..job("c", "ana", "root") }, 1).unwrap();
        bots.started("a", "s-a", 0, 1).unwrap();
        bots.finish("a", JobState::Failed, "The agent ended.", 0, 2).unwrap();
        assert!(bots.ready(2).is_empty());
        assert_eq!(bots.job("c").unwrap().state, JobState::Failed);
        assert!(bots.job("b").unwrap().report.contains("waited for \"a\""));
        bots.add_job(job("d", "ana", "root"), 3).unwrap();
        bots.started("d", "s-d", 0, 3).unwrap();
        assert_eq!(bots.cancel("root", 4).unwrap(), ["s-root", "s-d"]);
        bots.finish("d", JobState::Done, "late", 0, 5).unwrap();
        assert_eq!(bots.job("d").unwrap().state, JobState::Cancelled, "a cancelled job stays cancelled");
        assert!(bots.add_job(job("e", "ana", "root"), 6).is_err());
    }

    #[test]
    fn work_goes_neither_in_a_circle_nor_past_its_limits() {
        let mut bots = team();
        // Teams that point at each other: only the job's own chain can stop the circle.
        bots.save(Bot { captain: true, team: vec!["cy".into(), "otto".into()], ..bot("ben") }, 1).unwrap();
        bots.save(Bot { captain: true, team: vec!["ana".into()], ..bot("cy") }, 1).unwrap();
        bots.add_job(Job { budget: 100, no_merge: true, ..job("root", "otto", "") }, 1).unwrap();
        bots.started("root", "s", 0, 1).unwrap();
        assert!(bots.add_job(job("x", "dan", "root"), 1).unwrap_err().contains("not on the team"));
        bots.add_job(job("one", "ben", "root"), 1).unwrap();
        assert!(bots.job("one").unwrap().no_merge, "what the user forbade reaches every part");
        assert!(bots.add_job(job("x", "otto", "one"), 1).unwrap_err().contains("circle"));
        bots.add_job(job("two", "cy", "one"), 1).unwrap();
        assert!(bots.add_job(job("x", "ana", "two"), 1).unwrap_err().contains("at most 2 times"));
        bots.started("two", "s-two", 0, 1).unwrap();
        bots.finish("two", JobState::Done, "ok", 100, 2).unwrap();
        assert_eq!(bots.job("root").unwrap().state, JobState::Failed);
        assert!(bots.job("one").unwrap().report.contains("token limit"));

        let mut bots = team();
        bots.add_job(job("root", "otto", ""), 1).unwrap();
        for n in 0..MAX_JOBS {
            bots.add_job(job(&format!("n{n}"), "ana", "root"), 1).unwrap();
        }
        assert!(bots.add_job(job("x", "ana", "root"), 1).unwrap_err().contains("at most 16"));
    }

    fn records(events: Vec<Event>) -> Vec<Record> {
        events.into_iter().enumerate().map(|(seq, event)| Record { seq: seq as u64, at: 0, event }).collect()
    }

    fn user(text: &str) -> Event {
        Event::User { text: text.into(), attachments: Vec::new() }
    }

    fn ended(stop_reason: &str) -> Event {
        Event::TurnEnd { stop_reason: stop_reason.into(), tokens: Some(crate::event::Tokens { input: 5, output: 2, ..Default::default() }) }
    }

    #[test]
    fn a_job_is_read_from_its_own_part_of_the_session() {
        let asks = Event::Question { request: 7.into(), message: "Which?".into(), schema: Value::Null };
        let answered = Event::Answered { request: 7.into(), answer: Value::Null };
        let says = |text: &str| Event::AgentText { text: text.into() };
        let all = records(vec![user("old"), says("old"), ended("end_turn"), user("new"), Event::TurnStart, asks, answered, says("Do"), says("ne."), ended("end_turn")]);
        assert_eq!(progress(&all[..3], 3), Progress::Unsent, "an earlier turn is not this job's");
        assert_eq!(progress(&all[..5], 3), Progress::Working);
        assert_eq!(progress(&all[..6], 3), Progress::Waiting);
        assert_eq!(progress(&all[..7], 3), Progress::Working);
        assert_eq!(progress(&all, 3), Progress::Ended { state: JobState::Done, report: "Done.".into(), used: 7.into(), cut: false });
        let failed = records(vec![user("x"), Event::Error { text: "No quota".into() }, ended("error")]);
        assert_eq!(progress(&failed, 0), Progress::Ended { state: JobState::Failed, report: "No quota".into(), used: 7.into(), cut: false });
    }

    #[test]
    fn a_job_costs_what_the_session_cost_since_it_began() {
        let costs = |cost: f64| Event::Usage { used: 0, size: 0, cost: Some(cost) };
        let cost_from = |all: &[Record], from: u64| match progress(all, from) {
            Progress::Ended { used, .. } => used.cost,
            other => panic!("{other:?}"),
        };
        let mut events = vec![user("old"), costs(1.), ended("end_turn"), user("new"), costs(1.25), costs(1.5), ended("end_turn")];
        assert_eq!(cost_from(&records(events.clone()), 3), 0.5);
        // The agent started again and counts from zero.
        events.extend([costs(0.25), ended("end_turn")]);
        assert_eq!(cost_from(&records(events), 3), 0.75);
    }

    #[test]
    fn a_mention_in_a_group_reaches_that_bot_and_its_answer_returns_to_the_group() {
        let mut bots = team();
        let room = |id: &str| Room { id: id.into(), name: id.into(), members: vec!["ana".into(), "otto".into()], ..Room::default() };
        bots.save_room(room("one"), 1).unwrap();
        bots.save_room(room("two"), 1).unwrap();
        let says = |id: &str, text: &str| Message { id: id.into(), text: text.into(), ..Message::default() };
        bots.post("one", says("m1", "@ana count them, not @dan"), 2).unwrap();
        assert_eq!(bots.jobs.iter().map(|job| job.id.as_str()).collect::<Vec<_>>(), ["m1-ana"], "a bot outside the group is not asked");
        bots.started("m1-ana", "s", 0, 3).unwrap();
        bots.post("one", says("m2", "@ana and again"), 3).unwrap();
        assert!(bots.ready(3).is_empty(), "one request at a time in one session");
        bots.finish("m1-ana", JobState::Done, "Twelve.", 1, 4).unwrap();
        assert_eq!((bots.rooms[0].messages.len(), bots.rooms[0].messages[2].author.as_str()), (3, "ana"));
        assert!(bots.rooms[1].messages.is_empty());
        assert_eq!(bots.ready(5)[0].session, "s", "the bot goes on in its session of the group");
        bots.post("one", says("m3", "and now?"), 6).unwrap();
        let captain = bots.job("m3-otto").unwrap();
        assert!(captain.prompt.contains("ana: Twelve.") && captain.session.is_empty(), "{}", captain.prompt);
    }

    #[test]
    fn a_bot_reads_its_own_sessions_and_those_it_handed_on_only() {
        let mut bots = team();
        bots.add_job(job("root", "otto", ""), 1).unwrap();
        bots.started("root", "s-otto", 0, 1).unwrap();
        bots.add_job(job("part", "ana", "root"), 1).unwrap();
        bots.started("part", "s-part", 0, 1).unwrap();
        assert!(bots.reads("ana", "s-other", "ana") && bots.reads("ana", "s-user", ""));
        assert!(bots.reads("otto", "s-part", "ana"), "a captain reads what it handed on");
        assert!(!bots.reads("otto", "s-ana", "ana") && !bots.reads("ana", "s-otto", "otto") && !bots.reads("dan", "s-part", "ana"));
    }

    #[test]
    fn a_merge_takes_one_yes_and_none_where_the_user_forbade_it() {
        let mut bots = team();
        let ask = |id: &str, head: &str| Approval {
            id: id.into(),
            bot: "ana".into(),
            session: "s".into(),
            repo: "github.com/a/b".into(),
            kind: "pr".into(),
            number: 7,
            head: head.into(),
            merge: true,
            ..Approval::default()
        };
        bots.ask(ask("one", "aaa")).unwrap();
        bots.ask(ask("two", "bbb")).unwrap();
        assert!(bots.decide_approval("one", true).is_err(), "a newer revision replaced it");
        assert_eq!(bots.decide_approval("two", true).unwrap().head, "bbb");
        assert!(bots.decide_approval("two", true).is_err(), "a yes counts once");
        assert!(bots.ask(ask("three", "")).is_err());
        bots.add_job(Job { no_merge: true, ..job("j", "ana", "") }, 1).unwrap();
        bots.started("j", "s", 0, 1).unwrap();
        assert!(bots.ask(ask("four", "ccc")).unwrap_err().contains("not to merge"));
        bots.ask(Approval { job: "j".into(), merge: false, action: serde_json::json!({"type": "close"}), ..ask("five", "") }).unwrap();
        assert!(bots.held("j"), "the job waits for the decision");
        bots.read_only = true;
        assert!(bots.decide_approval("five", true).is_err(), "read only holds for the user's buttons too");
        bots.read_only = false;
        bots.decide_approval("five", false).unwrap();
        bots.outcome("five", "Nothing was done.");
        assert!(bots.verdicts("j").unwrap().contains("refused") && !bots.held("j"));
    }

    #[test]
    fn access_groups_and_read_only_guard_every_tool() {
        let mut bots = team();
        assert!(bots.allows("ana", "sessions", false).is_err(), "a new bot has no access");
        bots.save(Bot { access: Access::Read, ..bot("ana") }, 1).unwrap();
        assert!(bots.allows("ana", "sessions", false).is_ok() && bots.allows("ana", "sessions", true).is_err());
        bots.save(Bot { access: Access::Operate, tools: vec!["issues".into()], ..bot("ana") }, 1).unwrap();
        assert!(bots.allows("ana", "issues", true).is_ok() && bots.allows("ana", "sessions", false).is_err());
        bots.read_only = true;
        assert!(bots.allows("ana", "issues", true).is_err() && bots.allows("ana", "issues", false).is_ok());
        bots.read_only = false;
        bots.set_state("ana", BotState::Paused, 2).unwrap();
        assert!(bots.allows("ana", "issues", false).is_err());
    }

    #[test]
    fn a_job_is_taken_once_goes_on_after_a_restart_and_stops_a_crash_loop() {
        let mut bots = team();
        bots.add_job(job("j", "ana", ""), 1).unwrap();
        assert!(bots.add_job(job("j", "ana", ""), 1).is_err(), "the same event again starts nothing");
        bots.started("j", "s", 0, 1).unwrap();
        for _ in 0..MAX_RESUMES {
            bots.cut("j", "go on", 5, 0, 2).unwrap();
            assert_eq!((bots.job("j").unwrap().state, bots.job("j").unwrap().next.as_str()), (JobState::Working, "go on"));
        }
        bots.cut("j", "go on", 5, 0, 2).unwrap();
        assert_eq!(bots.job("j").unwrap().state, JobState::Failed);
        bots.resume("j", "again", 9, 3).unwrap();
        let resumed = bots.job("j").unwrap();
        assert_eq!((resumed.state, resumed.seq, resumed.session.as_str()), (JobState::Working, 9, "s"));
        assert!(bots.resume("j", "again", 9, 3).is_err());
    }

    #[test]
    fn a_suggestion_waits_for_a_yes_and_a_job_changes_hands_with_its_history() {
        let mut bots = team();
        bots.suggest(job("idea", "ana", ""), 1).unwrap();
        assert!(bots.ready(1).is_empty());
        bots.accept("idea", true, 2).unwrap();
        assert!(bots.accept("idea", true, 2).is_err());
        assert_eq!(bots.ready(2).len(), 1);
        bots.started("idea", "s-ana", 0, 2).unwrap();
        assert_eq!(bots.hand_over("idea", "dan", 3).unwrap().as_deref(), Some("s-ana"));
        let next = &bots.ready(3)[0];
        assert!(next.bot == "dan" && next.session.is_empty() && next.prompt.contains("ade://session/s-ana"));
        bots.add_job(job("root", "otto", ""), 3).unwrap();
        bots.add_job(job("part", "ana", "root"), 3).unwrap();
        assert!(bots.hand_over("part", "dan", 4).unwrap_err().contains("not on the team"));
    }

    #[test]
    fn equal_numbers_of_two_repositories_stay_apart_and_a_repeated_action_is_known() {
        let mut bots = team();
        let link = |repo: &str| Link { repo: repo.into(), kind: "issue".into(), number: 7 };
        bots.add_job(Job { links: vec![link("github.com/a/one")], ..job("j", "ana", "") }, 1).unwrap();
        bots.add_job(Job { links: vec![link("github.com/a/two")], ..job("k", "ben", "") }, 1).unwrap();
        assert_eq!(bots.jobs_on(&link("github.com/a/one")).iter().map(|job| job.id.as_str()).collect::<Vec<_>>(), ["j"]);
        bots.note(Action { job: "j".into(), key: "comment".into(), ok: true, ..Action::default() });
        assert!(bots.done_before("j", "comment").is_some() && bots.done_before("k", "comment").is_none() && bots.done_before("", "comment").is_none());
    }

    #[test]
    fn two_bots_never_share_a_device() {
        let mut bots = team();
        let on = |id: &str| Bot { computer: Computer { device: "D1".into(), ..Computer::default() }, ..bot(id) };
        bots.save(on("ana"), 1).unwrap();
        assert!(bots.save(on("dan"), 1).unwrap_err().contains("of its own"));
        bots.set_state("ana", BotState::Archived, 2).unwrap();
        bots.save(on("dan"), 2).unwrap();
    }

    #[test]
    fn a_later_part_makes_the_captain_wait_for_its_report_again() {
        let mut bots = team();
        bots.add_job(job("root", "otto", ""), 1).unwrap();
        bots.started("root", "s", 0, 1).unwrap();
        assert!(!bots.has_open_parts("root"));
        bots.add_job(job("a", "ana", "root"), 1).unwrap();
        assert!(bots.has_open_parts("root"));
        bots.finish("a", JobState::Done, "ok", 0, 2).unwrap();
        assert!(bots.has_open_parts("root"), "the captain was not told yet");
        assert_eq!(bots.reports().len(), 1);
        assert!(!bots.has_open_parts("root"));
        bots.add_job(job("b", "ana", "root"), 3).unwrap();
        assert!(bots.has_open_parts("root"));
    }

    #[test]
    fn a_direct_turn_becomes_a_job_that_hears_its_parts_and_the_users_decision_once() {
        let mut bots = team();
        bots.adopt(Job { session: "s9".into(), seq: 12, ..job("j", "otto", "") }, 1).unwrap();
        assert!(bots.ready(2).is_empty(), "its turn already runs");
        assert_eq!((bots.job("j").unwrap().state, bots.job("j").unwrap().seq), (JobState::Working, 12));
        bots.ask(Approval { id: "a".into(), job: "j".into(), title: "Close #4?".into(), ..Approval::default() }).unwrap();
        assert!(bots.held("j") && bots.verdicts("j").is_none());
        bots.decide_approval("a", true).unwrap();
        assert!(bots.held("j") && bots.verdicts("j").is_none(), "it is told once it is done, with what came of it");
        bots.outcome("a", "Closed.");
        assert!(bots.verdicts("j").unwrap().contains("Close #4?: approved. Closed."));
        assert!(bots.verdicts("j").is_none() && !bots.held("j"));
    }

    #[test]
    fn a_bot_runs_as_many_jobs_at_once_as_it_may() {
        let mut bots = team();
        bots.save(Bot { at_once: 2, ..bot("dan") }, 1).unwrap();
        for id in ["a", "b", "c"] {
            bots.add_job(job(id, "dan", ""), 1).unwrap();
        }
        let ids = |jobs: Vec<Job>| jobs.into_iter().map(|job| job.id).collect::<Vec<_>>();
        assert_eq!(ids(bots.ready(1)), ["a", "b"]);
        bots.started("a", "s1", 0, 1).unwrap();
        bots.waiting("a", true, 1).unwrap();
        bots.started("b", "s2", 0, 1).unwrap();
        assert!(bots.ready(1).is_empty() && bots.full("dan"), "a job that asks the user still counts");
        bots.finish("b", JobState::Done, "ok", 0, 2).unwrap();
        assert_eq!(ids(bots.ready(2)), ["c"]);
        assert!(!bots.full("dan"));
    }

    #[test]
    fn a_job_over_the_days_tokens_waits_until_they_are_a_day_old() {
        let mut bots = team();
        bots.save(Bot { daily_tokens: 100, ..bot("dan") }, 1).unwrap();
        bots.add_job(job("a", "dan", ""), 1).unwrap();
        bots.started("a", "s1", 0, 1).unwrap();
        bots.finish("a", JobState::Done, "ok", 100, 10).unwrap();
        bots.add_job(job("b", "dan", ""), 20).unwrap();
        assert!(bots.ready(20).is_empty());
        assert_eq!(bots.job("b").unwrap().state, JobState::Queued, "it waits, it does not fail");
        assert_eq!(bots.ready(10 + DAY).len(), 1);
        bots.save(Bot { daily_cost: 2., ..bot("dan") }, 21).unwrap();
        assert_eq!(bots.ready(22).len(), 1, "it cost nothing yet");
        bots.job_mut("a").unwrap().cost = 2.;
        assert!(bots.ready(22).is_empty());
    }

    #[test]
    fn a_bot_looks_for_work_on_its_own_only_when_told_to_and_never_piles_it_up() {
        let mut bots = team();
        assert!(!bots.look(1).unwrap(), "off until the user turns it on");
        bots.save(Bot { look_every: 4, daily_tokens: 100, ..bot("dan") }, 1).unwrap();
        assert!(bots.look(10).unwrap());
        assert!(!bots.look(10 + DAY).unwrap(), "the first one has not ended");
        let first = bots.ready(10).remove(0);
        assert!(first.look && first.bot == "dan" && first.session.is_empty());
        bots.started(&first.id, "s1", 0, 10).unwrap();
        assert!(!bots.found(&first.id, job("idea", "dan", ""), 11).unwrap());
        let idea = format!("{}-1", first.id);
        assert_eq!(bots.job(&idea).unwrap().state, JobState::Suggested);
        bots.finish(&first.id, JobState::Done, "One idea.", 40, 12).unwrap();
        assert!(!bots.job(&first.id).unwrap().unread, "the suggestion is the news, not the look");
        assert!(!bots.look(10 + 4 * HOUR).unwrap(), "the user did not decide yet");
        bots.accept(&idea, false, 13).unwrap();
        assert!(!bots.look(9 + 4 * HOUR).unwrap());
        assert!(bots.look(10 + 4 * HOUR).unwrap());
        let second = bots.ready(10 + 4 * HOUR).remove(0);
        assert_eq!(second.session, "s1", "it knows what it offered before");

        bots.finish(&second.id, JobState::Failed, "No model.", 40, 10 + 4 * HOUR).unwrap();
        assert!(!bots.look(DAY).unwrap(), "a failure waits for the user");
        bots.read(&second.id).unwrap();
        bots.job_mut(&second.id).unwrap().tokens = 100;
        assert!(!bots.look(DAY).unwrap(), "the day's tokens are used up");
        bots.bot_mut("dan").unwrap().project = "/other".into();
        assert!(bots.look(2 * DAY).unwrap());
        let moved = bots.job(&format!("look-dan-{}", 2 * DAY)).unwrap();
        assert_eq!((moved.project.as_str(), moved.session.as_str()), ("/other", ""), "another project, another conversation");
        bots.cancel(&format!("look-dan-{}", 2 * DAY), 2 * DAY).unwrap();
        bots.set_state("dan", BotState::Paused, 2 * DAY).unwrap();
        assert!(!bots.look(3 * DAY).unwrap(), "a paused bot rests");
        bots.clone_bot("dan", "copy", 3 * DAY).unwrap();
        assert_eq!(bots.bot("copy").unwrap().look_every, 0);
    }

    #[test]
    fn a_bot_that_may_starts_what_it_finds_up_to_a_limit_and_waits_after_a_failure() {
        let mut bots = team();
        bots.save(Bot { look_every: 1, look_starts: true, ..bot("dan") }, 1).unwrap();
        bots.look(1).unwrap();
        bots.started("look-dan-1", "s", 0, 1).unwrap();
        for _ in 0..MAX_FOUND {
            assert!(bots.found("look-dan-1", job("", "dan", ""), 2).unwrap());
        }
        assert!(bots.found("look-dan-1", job("", "dan", ""), 2).is_err());
        bots.finish("look-dan-1", JobState::Done, "", 0, 3).unwrap();
        let started = bots.ready(3);
        assert_eq!(started.len(), MAX_FOUND);
        assert!(started.iter().all(|job| !job.look), "they work as any job does");
        for job in &started {
            bots.finish(&job.id, JobState::Done, "ok", 0, 4).unwrap();
        }
        bots.job_mut("look-dan-1-1").unwrap().state = JobState::Failed;
        assert!(!bots.look(HOUR + 1).unwrap(), "it does not go on past a failure");
        bots.read("look-dan-1-1").unwrap();
        assert!(bots.look(HOUR + 1).unwrap());
    }

    #[test]
    fn a_bot_asked_about_a_session_reads_that_one_from_its_own_alone() {
        let mut bots = team();
        bots.add_job(Job { about: "mine".into(), ..job("a", "dan", "") }, 1).unwrap();
        bots.started("a", "s1", 0, 1).unwrap();
        let sent = &bots.job("a").unwrap().next;
        assert!(sent.starts_with("The user asks you about ade://session/mine") && sent.ends_with("do it"));
        assert!(bots.asked_about("s1", "mine"));
        assert!(!bots.asked_about("s1", "other") && !bots.asked_about("s2", "mine") && !bots.asked_about("s1", ""));
    }

    #[test]
    fn a_turn_after_a_job_that_must_not_merge_must_not_either() {
        let mut bots = team();
        bots.add_job(Job { no_merge: true, ..job("a", "dan", "") }, 1).unwrap();
        bots.started("a", "s1", 0, 1).unwrap();
        bots.finish("a", JobState::Done, "ok", 0, 2).unwrap();
        for (id, session, forbidden) in [("b", "s1", true), ("c", "s2", false)] {
            bots.adopt(Job { session: session.into(), ..job(id, "dan", "") }, 3).unwrap();
            assert_eq!(bots.job(id).unwrap().no_merge, forbidden);
        }
        let merge = Approval { id: "x".into(), job: "b".into(), session: "s1".into(), head: "abc".into(), merge: true, ..Approval::default() };
        assert!(bots.ask(merge).is_err());
    }

    #[test]
    fn a_clone_asks_for_its_permission_mode_again() {
        let mut bots = team();
        bots.save(Bot { mode: "full-access".into(), effort: "high".into(), ..bot("dan") }, 1).unwrap();
        bots.clone_bot("dan", "d2", 2).unwrap();
        let copy = bots.bot("d2").unwrap();
        assert_eq!((copy.mode.as_str(), copy.effort.as_str()), ("", "high"));
    }

    #[test]
    fn names_that_a_mention_cannot_tell_apart_are_one_and_a_copy_of_a_long_one_fits() {
        let mut bots = team();
        bots.save(Bot { name: "Żuk".into(), ..bot("z") }, 1).unwrap();
        assert!(bots.save(Bot { name: "żuk".into(), ..bot("y") }, 1).is_err());
        bots.save(Bot { name: "n".repeat(MAX_NAME), ..bot("dan") }, 1).unwrap();
        for id in ["d2", "d3"] {
            bots.clone_bot("dan", id, 2).unwrap();
            assert_eq!(bots.bot(id).unwrap().name.chars().count(), MAX_NAME);
        }
    }

    #[test]
    fn a_restored_bot_does_not_share_the_device_another_one_got_meanwhile() {
        let mut bots = team();
        let computer = Computer { device: "D1".into(), ..Computer::default() };
        bots.save(Bot { computer: computer.clone(), ..bot("ana") }, 1).unwrap();
        bots.set_state("ana", BotState::Archived, 2).unwrap();
        bots.save(Bot { computer, ..bot("cy") }, 3).unwrap();
        assert!(bots.set_state("ana", BotState::Active, 4).unwrap_err().contains("already works on this device"));
        bots.set_state("cy", BotState::Archived, 5).unwrap();
        bots.set_state("ana", BotState::Active, 6).unwrap();
    }

    #[test]
    fn an_edited_procedure_takes_its_new_title_and_stays_with_its_bot() {
        let mut bots = team();
        let procedure = Memory { kind: Kind::Procedure, title: "Tag".into(), ..memory("p", "ana", Scope::Private) };
        bots.remember(procedure.clone(), says("1. Tag", "1")).unwrap();
        bots.remember(Memory { title: "Release".into(), ..procedure.clone() }, says("1. Tag", "2")).unwrap();
        assert_eq!(bots.memories[0].title, "Release");
        assert!(bots.remember(Memory { bot: "dan".into(), ..procedure }, says("x", "3")).is_err());
    }

    #[test]
    fn a_turn_that_was_cut_off_still_counts_what_it_cost() {
        let mut bots = team();
        bots.add_job(job("j", "ana", ""), 1).unwrap();
        bots.started("j", "s", 0, 1).unwrap();
        let record = |seq, event| Record { seq, at: 0, event };
        let usage = Event::Usage { used: 0, size: 0, cost: Some(0.5) };
        let records = [record(0, Event::User { text: "do it".into(), attachments: vec![] }), record(1, usage)];
        assert_eq!(used(&records, 0).cost, 0.5);
        bots.cut("j", "go on", 2, used(&records, 0), 2).unwrap();
        assert_eq!(bots.job("j").unwrap().cost, 0.5);
    }

    #[test]
    fn a_turn_the_user_started_is_not_the_jobs_own_message() {
        let user = |seq, text: &str| Record { seq, at: 0, event: Event::User { text: text.into(), attachments: vec![] } };
        let records = [user(1, "do it"), user(4, "hello"), user(7, "do it")];
        assert_eq!((delivered(&records, 2, "do it"), delivered(&records, 5, "hello")), (Some(7), None));
        let mut bots = team();
        bots.add_job(job("j", "ana", ""), 1).unwrap();
        bots.started("j", "s", 2, 1).unwrap();
        bots.sent("j", 7).unwrap();
        assert_eq!((bots.job("j").unwrap().next.as_str(), bots.job("j").unwrap().seq), ("", 7));
    }

    #[test]
    fn a_bot_that_takes_over_and_one_the_user_linked_a_session_for_may_read_it() {
        assert_eq!(linked("see ade://session/a-1, (ade://session/b) and ade://session/a-1"), ["a-1", "b"]);
        let mut bots = team();
        bots.add_job(job("j", "ana", ""), 1).unwrap();
        bots.started("j", "s-ana", 0, 1).unwrap();
        bots.hand_over("j", "cy", 2).unwrap();
        bots.started("j", "s-cy", 0, 3).unwrap();
        assert!(bots.asked_about("s-cy", "s-ana") && !bots.asked_about("s-ana", "s-cy"));
        bots.save_room(Room { id: "r".into(), name: "Room".into(), members: vec!["dan".into()], ..Room::default() }, 4).unwrap();
        bots.post("r", Message { id: "m".into(), text: "Look at ade://session/mine".into(), ..Message::default() }, 5).unwrap();
        assert_eq!(bots.job("m-dan").unwrap().reads, ["mine"]);
    }
}
