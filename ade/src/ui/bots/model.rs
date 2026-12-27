//! What the bots' panel and pages show, worked out of the host's view: a bot's status, the panel's rows, the inbox, the
//! active work and the calendar's days (`bots-model.ts`). Everything here is a function of its arguments, so the count
//! in the panel and the list on the page cannot differ: both come from `active_work` with the same filter.

use std::collections::{HashMap, HashSet};

use ade_core::bots::plan::Import;
use ade_core::bots::{Approval, Bot, BotState, Job, JobState, Memory, Room, Verdict};
use ade_host::bots::{BotSession, View};
use jiff::{Timestamp, ToSpan as _, civil, tz::TimeZone};
use serde::{Deserialize, Serialize};

use crate::ui::kit::badge::Tone;

const MINUTE: u64 = 60_000;
const DAY: u64 = 24 * 60 * MINUTE;

/// The most urgent first: a question or an error stands before running work, and that before a result.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum BotStatus {
    Asks,
    Failed,
    Working,
    Unread,
    Paused,
    Idle,
}

impl BotStatus {
    pub fn label(self) -> &'static str {
        match self {
            BotStatus::Asks => "Needs you",
            BotStatus::Failed => "Failed",
            BotStatus::Working => "Working",
            BotStatus::Unread => "New result",
            BotStatus::Paused => "Paused",
            BotStatus::Idle => "Idle",
        }
    }

    /// Its name in the stored filter.
    pub fn key(self) -> &'static str {
        match self {
            BotStatus::Asks => "asks",
            BotStatus::Failed => "failed",
            BotStatus::Working => "working",
            BotStatus::Unread => "unread",
            BotStatus::Paused => "paused",
            BotStatus::Idle => "idle",
        }
    }

    pub const ALL: [BotStatus; 6] = [BotStatus::Asks, BotStatus::Failed, BotStatus::Working, BotStatus::Unread, BotStatus::Paused, BotStatus::Idle];
}

pub fn job_label(state: JobState) -> &'static str {
    match state {
        JobState::Queued => "Queued",
        JobState::Suggested => "Suggested",
        JobState::Working => "Working",
        JobState::Waiting => "Needs you",
        JobState::Done => "Done",
        JobState::Failed => "Failed",
        JobState::Cancelled => "Cancelled",
    }
}

pub fn job_tone(state: JobState) -> Tone {
    match state {
        JobState::Failed => Tone::Danger,
        JobState::Waiting | JobState::Suggested => Tone::Warning,
        JobState::Done => Tone::Success,
        JobState::Cancelled => Tone::Neutral,
        JobState::Queued | JobState::Working => Tone::Info,
    }
}

/// What belongs to each bot, found once for the whole view.
#[derive(Default)]
pub struct Belongings<'a> {
    pub jobs: Vec<&'a Job>,
    pub sessions: Vec<&'a BotSession>,
    pub approvals: Vec<&'a Approval>,
    pub memories: Vec<&'a Memory>,
}

pub type ByBot<'a> = HashMap<&'a str, Belongings<'a>>;

pub fn by_bot(view: &View) -> ByBot<'_> {
    let mut all: ByBot = view.bots.iter().map(|bot| (bot.id.as_str(), Belongings::default())).collect();
    for job in &view.jobs {
        if let Some(of) = all.get_mut(job.bot.as_str()) {
            of.jobs.push(job);
        }
    }
    for session in &view.sessions {
        if let Some(of) = all.get_mut(session.bot.as_str()) {
            of.sessions.push(session);
        }
    }
    for approval in &view.approvals {
        if let Some(of) = all.get_mut(approval.bot.as_str()) {
            of.approvals.push(approval);
        }
    }
    for memory in &view.memories {
        if let Some(of) = all.get_mut(memory.bot.as_str()) {
            of.memories.push(memory);
        }
    }
    all
}

/// What belongs to one bot.
pub fn belongings<'a>(view: &'a View, bot: &str) -> Belongings<'a> {
    Belongings {
        jobs: view.jobs.iter().filter(|one| one.bot == bot).collect(),
        sessions: view.sessions.iter().filter(|one| one.bot == bot).collect(),
        approvals: view.approvals.iter().filter(|one| one.bot == bot).collect(),
        memories: view.memories.iter().filter(|one| one.bot == bot).collect(),
    }
}

pub fn status_of(bot: &Bot, of: Option<&Belongings>) -> BotStatus {
    let none = Belongings::default();
    let of = of.unwrap_or(&none);
    let sessions = || of.sessions.iter().filter(|session| !session.archived);
    if of.jobs.iter().any(|job| matches!(job.state, JobState::Waiting | JobState::Suggested))
        || sessions().any(|session| session.asks)
        || of.approvals.iter().any(|approval| approval.verdict == Verdict::Open)
        || of.memories.iter().any(|memory| memory.proposed.is_some())
    {
        BotStatus::Asks
    } else if of.jobs.iter().any(|job| job.state == JobState::Failed && job.unread) || sessions().any(|one| one.failed && one.unread) {
        BotStatus::Failed
    } else if of.jobs.iter().any(|job| job.state == JobState::Working) || sessions().any(|session| session.running) {
        BotStatus::Working
    } else if of.jobs.iter().any(|job| job.unread && job.parent.is_empty()) || sessions().any(|session| session.unread) {
        BotStatus::Unread
    } else if bot.state == BotState::Paused {
        BotStatus::Paused
    } else {
        BotStatus::Idle
    }
}

/// How what a bot's row says under its name is colored.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineTone {
    Asks,
    Failed,
    Working,
    Plain,
}

/// What a bot's row says under its name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub text: String,
    pub tone: LineTone,
}

/// The first words of a reply on one line, without the marks of Markdown.
pub fn headline(text: &str) -> String {
    let line = text.split('\n').find(|one| one.chars().any(char::is_alphanumeric) && !one.starts_with("```")).unwrap_or_default();
    let line = line.trim_start_matches(|c: char| c.is_whitespace() || matches!(c, '>' | '#' | '*' | '+' | '-'));
    // `[text](address)` reads as its text.
    let (mut plain, mut rest) = (String::with_capacity(line.len()), line);
    while let Some(open) = rest.find('[') {
        let link = rest[open + 1..].find(']').filter(|close| *close > 0).and_then(|close| {
            let after = &rest[open + 1 + close + 1..];
            let end = after.strip_prefix('(')?.find(')')?;
            Some((&rest[open + 1..open + 1 + close], &after[end + 2..]))
        });
        match link {
            Some((words, after)) => {
                plain.push_str(&rest[..open]);
                plain.push_str(words);
                rest = after;
            }
            None => {
                plain.push_str(&rest[..=open]);
                rest = &rest[open + 1..];
            }
        }
    }
    plain.push_str(rest);
    plain.replace("**", "").replace("__", "").replace('`', "").trim().chars().take(160).collect()
}

/// `text`, or `other` when it is empty.
fn or<'a>(text: &'a str, other: &'a str) -> &'a str {
    if text.is_empty() { other } else { text }
}

/// As in a list of chats: its question, what it works on, or what it said last. Its role until it said something.
pub fn line_of(bot: &Bot, of: Option<&Belongings>, status: BotStatus) -> Line {
    let none = Belongings::default();
    let of = of.unwrap_or(&none);
    let mut jobs = of.jobs.clone();
    jobs.sort_by_key(|job| std::cmp::Reverse(job.updated));
    let mut sessions: Vec<&BotSession> = of.sessions.iter().copied().filter(|one| !one.archived).collect();
    sessions.sort_by_key(|one| std::cmp::Reverse(one.updated));
    let job_in = |state: JobState| jobs.iter().find(|job| job.state == state);
    if status == BotStatus::Asks {
        let text = if let Some(approval) = of.approvals.iter().find(|one| one.verdict == Verdict::Open) {
            approval.title.clone()
        } else if let Some(waiting) = job_in(JobState::Waiting) {
            let said = of.sessions.iter().find(|one| !waiting.session.is_empty() && one.id == waiting.session).map_or("", |one| &one.said);
            or(said, &waiting.title).to_string()
        } else if let Some(asked) = sessions.iter().find(|session| session.asks) {
            or(&asked.said, &asked.title).to_string()
        } else if let Some(idea) = job_in(JobState::Suggested) {
            format!("Suggests: {}", idea.title)
        } else {
            "Proposes a memory".into()
        };
        return Line { text: or(&headline(&text), "Needs you").to_string(), tone: LineTone::Asks };
    }
    if status == BotStatus::Working {
        let work = job_in(JobState::Working).map(|job| job.title.as_str()).filter(|title| !title.is_empty());
        let work = work.or_else(|| sessions.iter().find(|one| one.running).map(|one| one.title.as_str())).unwrap_or_default();
        return Line { text: or(&headline(work), "Working").to_string(), tone: LineTone::Working };
    }
    if bot.state == BotState::Paused {
        return Line { text: "Paused".into(), tone: LineTone::Plain };
    }
    let reports = jobs.iter().filter(|job| !job.report.is_empty() && job.state.ended()).map(|job| (job.updated, job.report.as_str()));
    let said = sessions.iter().filter(|one| !one.said.is_empty()).map(|one| (one.updated, one.said.as_str()));
    // The first of two as old as each other, as the web's stable sort has it.
    let last = reports.chain(said).fold(None, |last: Option<(u64, &str)>, one| if last.is_none_or(|last| one.0 > last.0) { Some(one) } else { last });
    let words = headline(last.map_or("", |(_, text)| text));
    let text = or(or(&words, &bot.role), "No messages yet").to_string();
    Line { text, tone: if status == BotStatus::Failed { LineTone::Failed } else { LineTone::Plain } }
}

/// When the bot last did something; 0 for never.
pub fn last_active(of: Option<&Belongings>) -> u64 {
    of.map_or(0, |of| of.sessions.iter().map(|one| one.updated).chain(of.jobs.iter().map(|job| job.updated)).max().unwrap_or(0))
}

/// An age as the panel shows it: "now", "9m", "20h", "3d", "5w".
pub fn age(at: u64, now: u64) -> String {
    if at == 0 {
        return String::new();
    }
    let minutes = now.saturating_sub(at) / MINUTE;
    let days = minutes / (24 * 60);
    match minutes {
        0 => "now".into(),
        1..60 => format!("{minutes}m"),
        60..1440 => format!("{}h", minutes / 60),
        _ if days < 14 => format!("{days}d"),
        _ if days < 365 => format!("{}w", days / 7),
        _ => format!("{}y", days / 365),
    }
}

// ---- The panel ------------------------------------------------------------------------------------------------------

/// Which bots the panel lists, as `ade.bots.panel.v1` keeps it; an empty text leaves every bot in.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct PanelFilter {
    /// `captains` or `performers`.
    pub role: String,
    pub group: String,
    pub project: String,
    /// A status, or `archived`, which is not one a bot shows: it lists the bots the panel leaves out otherwise.
    pub status: String,
}

impl PanelFilter {
    pub fn on(&self) -> bool {
        *self != PanelFilter::default()
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum PanelItem<'a> {
    Bot(&'a Bot),
    /// Bots side by side, as many as the panel's width holds.
    Faces(Vec<&'a Bot>),
    /// Under the faces, what belongs to the one that is unfolded: a field for an order and its conversations.
    Order(&'a Bot),
    Talk {
        bot: &'a Bot,
        session: &'a BotSession,
    },
    Talks {
        bot: &'a Bot,
        count: usize,
    },
    Group {
        key: String,
        name: String,
        project: String,
        collapsed: bool,
        bots: Vec<&'a Bot>,
    },
    Note(&'static str),
}

impl PanelItem<'_> {
    pub fn key(&self) -> String {
        match self {
            PanelItem::Bot(bot) => bot.id.clone(),
            PanelItem::Faces(bots) => format!("faces:{}", bots[0].id),
            PanelItem::Order(bot) => format!("order:{}", bot.id),
            PanelItem::Talk { session, .. } => format!("talk:{}", session.id),
            PanelItem::Talks { bot, .. } => format!("talks:{}", bot.id),
            PanelItem::Group { key, .. } => key.clone(),
            PanelItem::Note(_) => "note:bots".into(),
        }
    }

    /// The rows' heights; a bot's fits a 22 px figure beside its name and what it said.
    pub fn height(&self) -> f32 {
        match self {
            PanelItem::Bot(_) => 44.,
            PanelItem::Faces(_) => 82.,
            PanelItem::Order(_) => 42.,
            PanelItem::Talk { .. } | PanelItem::Group { .. } => 30.,
            PanelItem::Talks { .. } => 28.,
            PanelItem::Note(_) => 40.,
        }
    }

    /// What the arrow keys stop at in a row of the panel, from left to right.
    pub fn stops(&self) -> Vec<String> {
        match self {
            PanelItem::Note(_) => Vec::new(),
            PanelItem::Faces(bots) => bots.iter().map(|bot| bot.id.clone()).collect(),
            _ => vec![self.key()],
        }
    }
}

/// How many faces stand side by side in a panel this wide.
pub fn columns_in(width: f32) -> usize {
    (((width - 16.) / 80.).floor().max(2.) as usize).min(8)
}

pub fn talk_status(session: &BotSession) -> BotStatus {
    if session.asks {
        BotStatus::Asks
    } else if session.failed && session.unread {
        BotStatus::Failed
    } else if session.running {
        BotStatus::Working
    } else if session.unread {
        BotStatus::Unread
    } else {
        BotStatus::Idle
    }
}

/// A bot's conversations that are not archived, those that need a look first.
pub fn talks_of<'a>(of: Option<&Belongings<'a>>) -> Vec<&'a BotSession> {
    let mut talks: Vec<&BotSession> = of.map(|of| of.sessions.iter().copied().filter(|session| !session.archived).collect()).unwrap_or_default();
    talks.sort_by_key(|session| (talk_status(session), std::cmp::Reverse(session.updated)));
    talks
}

/// How many of them unfold under a face.
const TALKS: usize = 5;

/// The bots the panel's filter lets through; with `unread`, only those with something new for the user.
pub fn shown_bots<'a>(view: &'a View, filter: &PanelFilter, of: &ByBot, unread: bool, hidden: &HashSet<String>) -> Vec<&'a Bot> {
    let archived = filter.status == "archived";
    let shown = |bot: &&Bot| {
        let status = || status_of(bot, of.get(bot.id.as_str()));
        !hidden.contains(&bot.project)
            && (!unread || matches!(status(), BotStatus::Asks | BotStatus::Failed | BotStatus::Unread))
            && (bot.state == BotState::Archived) == archived
            && (filter.role.is_empty() || bot.captain == (filter.role == "captains"))
            && (filter.group.is_empty() || bot.group == filter.group)
            && (filter.project.is_empty() || bot.project == filter.project)
            && (filter.status.is_empty() || archived || status().key() == filter.status)
    };
    view.bots.iter().filter(shown).collect()
}

/// Captains lead wherever they stand; the others keep their order.
fn captains_first<'a>(bots: &[&'a Bot]) -> Vec<&'a Bot> {
    let (mut captains, others): (Vec<&Bot>, Vec<&Bot>) = bots.iter().partition(|bot| bot.captain);
    captains.extend(others);
    captains
}

/// The bots listed among their project's sessions, by project in the order they come. A search keeps those it names.
pub fn project_bots<'a>(bots: &[&'a Bot], query: &str) -> Vec<(&'a str, Vec<&'a Bot>)> {
    let mut projects: Vec<(&str, Vec<&Bot>)> = Vec::new();
    for bot in captains_first(&named(bots, query)).into_iter().filter(|bot| !bot.project.is_empty()) {
        match projects.iter_mut().find(|(project, _)| *project == bot.project) {
            Some((_, bots)) => bots.push(bot),
            None => projects.push((&bot.project, vec![bot])),
        }
    }
    projects
}

pub fn named<'a>(bots: &[&'a Bot], query: &str) -> Vec<&'a Bot> {
    let words = query.trim().to_lowercase();
    bots.iter().copied().filter(|bot| words.is_empty() || format!("{} {}", bot.name, bot.role).to_lowercase().contains(&words)).collect()
}

/// What a folder is called: its last part.
pub fn folder_name(path: &str) -> &str {
    path.split(['/', '\\']).rfind(|part| !part.is_empty()).unwrap_or(path)
}

pub struct PanelInput<'a> {
    pub view: &'a View,
    pub of: &'a ByBot<'a>,
    pub filter: &'a PanelFilter,
    pub collapsed: &'a [String],
    /// The sidebar lists the projects, each with its bots; otherwise the panel does, under a heading for each.
    pub projects: bool,
    pub query: &'a str,
    /// Only the bots with something new.
    pub unread: bool,
    /// Projects the user hid: their bots go with them.
    pub hidden: &'a HashSet<String>,
    /// How many faces stand side by side; none lists the bots as rows.
    pub columns: usize,
    /// The bot whose conversations are unfolded under its face.
    pub unfolded: Option<&'a str>,
}

pub fn panel_items<'a>(input: &PanelInput<'a>) -> Vec<PanelItem<'a>> {
    let all = shown_bots(input.view, input.filter, input.of, input.unread, input.hidden);
    let shown = captains_first(&named(&all, input.query));
    let mut items = Vec::new();
    let free: Vec<&Bot> = shown.iter().copied().filter(|bot| bot.project.is_empty()).collect();
    let stand = |bots: &[&'a Bot], items: &mut Vec<PanelItem<'a>>| {
        if input.columns == 0 {
            items.extend(bots.iter().copied().map(PanelItem::Bot));
            return;
        }
        for line in bots.chunks(input.columns) {
            items.push(PanelItem::Faces(line.to_vec()));
            let Some(bot) = line.iter().copied().find(|one| input.unfolded == Some(&one.id)) else { continue };
            let talks = talks_of(input.of.get(bot.id.as_str()));
            items.push(PanelItem::Order(bot));
            items.extend(talks.iter().take(TALKS).map(|session| PanelItem::Talk { bot, session }));
            if talks.len() > TALKS {
                items.push(PanelItem::Talks { bot, count: talks.len() });
            }
        }
    };
    let heading = |key: String, name: &str, project: &str, bots: Vec<&'a Bot>, items: &mut Vec<PanelItem<'a>>| {
        let collapsed = input.collapsed.contains(&key);
        items.push(PanelItem::Group { key, name: name.into(), project: project.into(), collapsed, bots: bots.clone() });
        if !collapsed {
            stand(&bots, items);
        }
    };
    stand(&free.iter().copied().filter(|bot| bot.group.is_empty()).collect::<Vec<_>>(), &mut items);
    for name in group_names(free.iter().copied()) {
        heading(format!("group:{name}"), &name, "", free.iter().copied().filter(|bot| bot.group == name).collect(), &mut items);
    }
    if !input.projects {
        for (project, bots) in project_bots(&shown, "") {
            heading(format!("project:{project}"), folder_name(project), project, bots, &mut items);
        }
    }
    if shown.is_empty() && input.query.trim().is_empty() {
        items.push(PanelItem::Note(if input.unread {
            "No bot has anything new"
        } else if input.filter.on() {
            "No bots match the filter"
        } else {
            "No bots yet"
        }));
    }
    items
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Up,
    Down,
    Left,
    Right,
}

/// Where an arrow key goes from `key`: up and down by rows, left and right along the faces.
pub fn step_from(items: &[PanelItem], key: &str, to: Step) -> Option<String> {
    let rows: Vec<Vec<String>> = items.iter().map(PanelItem::stops).collect();
    step_in(&rows.iter().map(Vec::as_slice).collect::<Vec<_>>(), key, to)
}

/// The same among the stops of the rows alone.
pub fn step_in(rows: &[&[String]], key: &str, to: Step) -> Option<String> {
    let rows: Vec<&[String]> = rows.iter().copied().filter(|row| !row.is_empty()).collect();
    let row = rows.iter().position(|stops| stops.iter().any(|stop| stop == key))?;
    let before = |at: usize| at.checked_sub(1);
    if matches!(to, Step::Left | Step::Right) {
        let flat: Vec<&String> = rows.iter().copied().flatten().collect();
        let at = flat.iter().position(|stop| *stop == key)?;
        return flat.get(if to == Step::Left { before(at)? } else { at + 1 }).map(|stop| stop.to_string());
    }
    let next = rows.get(if to == Step::Up { before(row)? } else { row + 1 })?;
    let at = rows[row].iter().position(|stop| stop == key)?;
    next.get(at.min(next.len() - 1)).cloned()
}

pub fn group_names<'a>(bots: impl IntoIterator<Item = &'a Bot>) -> Vec<String> {
    let mut names: Vec<String> = bots.into_iter().map(|bot| bot.group.clone()).filter(|group| !group.is_empty()).collect();
    names.sort_by_cached_key(|name| (name.to_lowercase(), name.clone()));
    names.dedup();
    names
}

/// The group conversations, the newest first; a search finds them by name and by member.
pub fn rooms_of<'a>(view: &'a View, search: &str) -> Vec<&'a Room> {
    let words = search.trim().to_lowercase();
    let name = |id: &String| view.bots.iter().find(|bot| bot.id == *id).map_or("", |bot| bot.name.as_str());
    let found = |room: &&Room| {
        let mut said = room.name.clone();
        for member in &room.members {
            said.push(' ');
            said.push_str(name(member));
        }
        said.to_lowercase().contains(&words)
    };
    let mut rooms: Vec<&Room> = view.rooms.iter().filter(found).collect();
    rooms.sort_by_key(|room| std::cmp::Reverse(room_at(room)));
    rooms
}

pub fn room_at(room: &Room) -> u64 {
    room.messages.last().map_or(room.created, |message| message.at)
}

/// The bot moved to a place of the sidebar: `group:<name>`, empty for none, or `project:<folder>`. None where it is.
pub fn dropped(bot: &Bot, place: &str) -> Option<Bot> {
    let mut moved = bot.clone();
    if let Some(group) = place.strip_prefix("group:") {
        (moved.project, moved.group) = (String::new(), group.into());
    } else {
        moved.project = place.strip_prefix("project:")?.into();
    }
    (moved != *bot).then_some(moved)
}

// ---- Inbox ----------------------------------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum InboxKind {
    Question,
    Approval,
    Suggestion,
    Rule,
    Error,
    Result,
    Message,
}

impl InboxKind {
    pub const ALL: [InboxKind; 7] = [InboxKind::Question, InboxKind::Approval, InboxKind::Suggestion, InboxKind::Rule, InboxKind::Error, InboxKind::Result, InboxKind::Message];

    pub fn label(self) -> &'static str {
        match self {
            InboxKind::Question => "Question",
            InboxKind::Approval => "Approval",
            InboxKind::Suggestion => "Suggested job",
            InboxKind::Rule => "Memory change",
            InboxKind::Error => "Error",
            InboxKind::Result => "Result",
            InboxKind::Message => "Message",
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            InboxKind::Question => "question",
            InboxKind::Approval => "approval",
            InboxKind::Suggestion => "suggestion",
            InboxKind::Rule => "rule",
            InboxKind::Error => "error",
            InboxKind::Result => "result",
            InboxKind::Message => "message",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct InboxEntry<'a> {
    pub key: String,
    pub kind: InboxKind,
    pub bot: &'a str,
    pub at: u64,
    pub title: String,
    pub text: String,
    pub job: Option<&'a Job>,
    /// Empty without one.
    pub session: &'a str,
    pub approval: Option<&'a Approval>,
    pub memory: Option<&'a Memory>,
    pub import: Option<&'a Import>,
}

/// What waits for the user or was not looked at yet, the newest first.
pub fn inbox(view: &View) -> Vec<InboxEntry<'_>> {
    let mut entries = Vec::new();
    let mut worked: HashSet<&str> = HashSet::new();
    let blank = |key: String, kind, bot, at, title: String, text: String| InboxEntry { key, kind, bot, at, title, text, job: None, session: "", approval: None, memory: None, import: None };
    for job in &view.jobs {
        if !job.session.is_empty() && (!job.state.ended() || job.unread) {
            worked.insert(&job.session);
        }
        let (kind, text) = match job.state {
            JobState::Waiting => (InboxKind::Question, or(&job.report, "It asked something in its session.")),
            JobState::Suggested => (InboxKind::Suggestion, job.prompt.as_str()),
            JobState::Failed if job.unread => (InboxKind::Error, job.report.as_str()),
            // A part's result goes to its captain, who answers with one report.
            JobState::Done if job.unread && job.parent.is_empty() => (InboxKind::Result, job.report.as_str()),
            _ => continue,
        };
        entries.push(InboxEntry { job: Some(job), session: &job.session, ..blank(format!("job:{}", job.id), kind, &job.bot, job.updated, job.title.clone(), text.into()) });
    }
    for approval in view.approvals.iter().filter(|one| one.verdict == Verdict::Open) {
        entries.push(InboxEntry {
            approval: Some(approval),
            session: &approval.session,
            job: view.jobs.iter().find(|job| job.id == approval.job),
            ..blank(format!("approval:{}", approval.id), InboxKind::Approval, &approval.bot, approval.at, approval.title.clone(), approval.detail.clone())
        });
    }
    for memory in &view.memories {
        let Some(proposed) = &memory.proposed else { continue };
        let title = match (memory.title.as_str(), memory.current()) {
            ("", Some(_)) => "A changed rule",
            ("", None) => "A new rule",
            (title, _) => title,
        };
        entries.push(InboxEntry {
            memory: Some(memory),
            session: &proposed.source.session,
            ..blank(format!("memory:{}", memory.id), InboxKind::Rule, &memory.bot, proposed.at, title.into(), or(&proposed.text, "Forget it.").into())
        });
    }
    for session in view.sessions.iter().filter(|one| !one.archived && !worked.contains(one.id.as_str())) {
        let (kind, text) = match (session.asks, session.unread, session.failed) {
            (true, ..) => (InboxKind::Question, "It asked something in its session."),
            (_, true, true) => (InboxKind::Error, "Its last turn failed."),
            (_, true, false) => (InboxKind::Message, "A new reply."),
            _ => continue,
        };
        entries.push(InboxEntry { session: &session.id, ..blank(format!("session:{}", session.id), kind, &session.bot, session.updated, session.title.clone(), text.into()) });
    }
    for one in view.imports.iter().filter(|one| !one.analysis.stopped.is_empty() && !one.running) {
        let title = format!("Import of {}", one.name);
        entries.push(InboxEntry { import: Some(one), ..blank(format!("import:{}", one.id), InboxKind::Error, &one.bot, one.updated, title, one.analysis.stopped.clone()) });
    }
    entries.sort_by(|a, b| b.at.cmp(&a.at).then_with(|| a.key.cmp(&b.key)));
    entries
}

// ---- Active work ----------------------------------------------------------------------------------------------------

/// Which work the page lists, as `ade.bots.panel.v1` keeps it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct WorkFilter {
    pub bot: String,
    /// `queued`, `working` or `waiting`.
    pub state: String,
    pub project: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct WorkEntry<'a> {
    pub key: String,
    pub bot: &'a str,
    pub title: &'a str,
    pub state: JobState,
    /// None for a turn the user started in a conversation.
    pub job: Option<&'a Job>,
    pub session: &'a str,
    pub project: &'a str,
    /// Why a queued job does not start.
    pub why: String,
    /// The parts that ended, and all of them.
    pub parts: (usize, usize),
    /// With the parts' tokens for a job the user started.
    pub tokens: u64,
    /// In dollars, as far as the agents price their requests; with the parts' too.
    pub cost: f64,
    pub depth: usize,
    pub at: u64,
}

/// The jobs that did not end and the turns running outside of jobs; a captain's parts right under it.
pub fn active_work<'a>(view: &'a View, filter: &WorkFilter, now: u64) -> Vec<WorkEntry<'a>> {
    struct Walk<'a> {
        view: &'a View,
        jobs: HashMap<&'a str, &'a Job>,
        parts: HashMap<&'a str, Vec<&'a Job>>,
        now: u64,
        entries: Vec<WorkEntry<'a>>,
    }
    impl<'a> Walk<'a> {
        fn below(&self, job: &Job) -> Vec<&'a Job> {
            self.parts.get(job.id.as_str()).cloned().unwrap_or_default()
        }

        fn whole(&self, job: &Job) -> (u64, f64) {
            self.below(job).into_iter().map(|part| self.whole(part)).fold((job.tokens, job.cost), |(tokens, cost), part| (tokens + part.0, cost + part.1))
        }

        fn add(&mut self, job: &'a Job, depth: usize) {
            let mut below = self.below(job);
            if !job.state.ended() && job.state != JobState::Suggested {
                let bot = self.view.bots.iter().find(|bot| bot.id == job.bot);
                // Asked about a session, a bot works in that session's project, whatever its own is.
                let place = self.view.sessions.iter().find(|session| session.id == job.session).map_or("", |session| &session.project);
                let (tokens, cost) = self.whole(job);
                self.entries.push(WorkEntry {
                    key: format!("job:{}", job.id),
                    bot: &job.bot,
                    title: &job.title,
                    state: job.state,
                    job: Some(job),
                    session: &job.session,
                    project: or(or(place, &job.project), bot.map_or("", |bot| &bot.project)),
                    why: why_queued(job, &self.jobs, bot, self.view.read_only, self.now),
                    parts: (below.iter().filter(|part| part.state.ended()).count(), below.len()),
                    tokens,
                    cost,
                    depth,
                    at: job.updated,
                });
            }
            // A part can outlive a parent only while the engine stops it; it still shows.
            below.sort_by_key(|part| part.created);
            for part in below {
                self.add(part, depth + 1);
            }
        }
    }
    let mut parts: HashMap<&str, Vec<&Job>> = HashMap::new();
    for job in view.jobs.iter().filter(|job| !job.parent.is_empty()) {
        parts.entry(&job.parent).or_default().push(job);
    }
    let mut walk = Walk { view, jobs: view.jobs.iter().map(|job| (job.id.as_str(), job)).collect(), parts, now, entries: Vec::new() };
    let mut roots: Vec<&Job> = view.jobs.iter().filter(|job| !walk.jobs.contains_key(job.parent.as_str())).collect();
    roots.sort_by_key(|job| std::cmp::Reverse(job.created));
    for job in roots {
        walk.add(job, 0);
    }
    let mut entries = walk.entries;
    let worked: HashSet<&str> = view.jobs.iter().filter(|job| !job.state.ended()).map(|job| job.session.as_str()).collect();
    for session in view.sessions.iter().filter(|one| (one.running || one.asks) && !worked.contains(one.id.as_str())) {
        entries.push(WorkEntry {
            key: format!("session:{}", session.id),
            bot: &session.bot,
            title: &session.title,
            state: if session.asks { JobState::Waiting } else { JobState::Working },
            job: None,
            session: &session.id,
            project: &session.project,
            why: String::new(),
            parts: (0, 0),
            tokens: 0,
            cost: 0.,
            depth: 0,
            at: session.updated,
        });
    }
    let state = |state| match state {
        JobState::Queued => "queued",
        JobState::Working => "working",
        _ => "waiting",
    };
    entries.retain(|entry| {
        (filter.bot.is_empty() || entry.bot == filter.bot) && (filter.state.is_empty() || state(entry.state) == filter.state) && (filter.project.is_empty() || entry.project == filter.project)
    });
    entries
}

fn why_queued(job: &Job, jobs: &HashMap<&str, &Job>, bot: Option<&Bot>, read_only: bool, now: u64) -> String {
    if job.state != JobState::Queued {
        return String::new();
    }
    if read_only {
        return "Bots are read-only. It starts once you turn that off.".into();
    }
    if let Some(bot) = bot.filter(|bot| bot.state == BotState::Paused) {
        return format!("{} is paused.", bot.name);
    }
    let before: Vec<&str> = job.after.iter().filter_map(|id| jobs.get(id.as_str())).filter(|one| !one.state.ended()).map(|one| one.title.as_str()).collect();
    if !before.is_empty() {
        return format!("Waits for {}.", before.join(", "));
    }
    if let Some(bot) = bot {
        // The limits `Bots::ready` holds a job back by.
        let own = || jobs.values().filter(|one| one.bot == bot.id);
        let today = || own().filter(|one| one.updated + DAY > now);
        let limit = if bot.daily_tokens > 0 && today().map(|one| one.tokens).sum::<u64>() >= bot.daily_tokens {
            Some(format!("{} tokens", amount(bot.daily_tokens)))
        } else if bot.daily_cost > 0. && today().map(|one| one.cost).sum::<f64>() >= bot.daily_cost {
            Some(dollars(bot.daily_cost))
        } else {
            None
        };
        if let Some(limit) = limit {
            return format!("{} used its {limit} for 24 hours. It starts once older work is a day old.", bot.name);
        }
        let running = own().filter(|one| matches!(one.state, JobState::Working | JobState::Waiting)).count();
        if bot.at_once > 0 && running >= bot.at_once as usize {
            return if bot.at_once == 1 { format!("{} does one job at once.", bot.name) } else { format!("{} does {} jobs at once.", bot.name, bot.at_once) };
        }
    }
    "Starts when the bot is free.".into()
}

/// "$1.24"; a cost under a cent says so.
pub fn dollars(cost: f64) -> String {
    if cost > 0. && cost < 0.01 { "under $0.01".into() } else { format!("${cost:.2}") }
}

/// 1 234 as "1.2k", 1 234 567 as "1.2M".
pub fn amount(count: u64) -> String {
    if count < 1000 {
        return count.to_string();
    }
    let (value, unit) = if count < 999_950 { (count as f64 / 1e3, "k") } else { (count as f64 / 1e6, "M") };
    // As `toFixed` and `Math.round` have it: a half goes up.
    let shown = if value < 10. { format!("{:.1}", (value * 10. + 1e-9).round() / 10.).trim_end_matches(".0").to_string() } else { value.round().to_string() };
    shown + unit
}

// ---- Imports --------------------------------------------------------------------------------------------------------

/// How many messages the running pass over an import has read, and how many there are. The second pass counts under
/// `check:<conversation>`.
pub fn read_in_pass(import: &Import) -> (usize, usize) {
    use ade_core::bots::analysis::Phase;
    let analysis = &import.analysis;
    let all = import.conversations.iter().map(|each| each.messages as usize).sum();
    let checking = analysis.phase == Phase::Checking;
    if !checking && analysis.phase != Phase::Reading {
        return (all, all);
    }
    let partial = |id: &String| analysis.partial.get(id).map_or(0, HashSet::len);
    let read: usize = analysis.read.iter().filter(|(id, _)| id.starts_with("check:") == checking).map(|(id, messages)| messages.len().saturating_sub(partial(id))).sum();
    (read.min(all), all)
}

// ---- Links, mentions, calendar --------------------------------------------------------------------------------------

/// The jobs on an issue or pull request, `kind` being `issue` or `pr`. Its repository is part of what names it: two
/// repositories have a #12 each.
pub fn jobs_on<'a>(view: &'a View, repo: &str, kind: &str, number: u64) -> Vec<&'a Job> {
    let repo = repo.to_lowercase();
    view.jobs.iter().filter(|job| job.links.iter().any(|link| link.kind == kind && link.number == number && link.repo == repo)).collect()
}

/// The bot a message starts with, as `@name`, and what it is asked; the longest name wins.
pub fn asked_bot<'a, 'b>(text: &'b str, bots: &[&'a Bot]) -> Option<(&'a Bot, &'b str)> {
    let from = text.trim_start().strip_prefix('@')?;
    let after = |name: &str| {
        let end = from.char_indices().nth(name.chars().count()).map_or(from.len(), |(at, _)| at);
        let whole = from[..end].to_lowercase() == name.to_lowercase();
        // `@ana.md` is a file and `@anabel` somebody else.
        let ends = from[end..].chars().next().is_none_or(|c| c.is_whitespace() || matches!(c, ',' | ':' | '!' | '?'));
        (whole && ends && !name.is_empty()).then(|| &from[end..])
    };
    let found = bots.iter().filter_map(|bot| Some((*bot, after(&bot.name)?)));
    let (bot, rest) = found.reduce(|best, one| if one.0.name.chars().count() > best.0.name.chars().count() { one } else { best })?;
    Some((bot, rest.trim_start_matches(|c: char| c.is_whitespace() || matches!(c, ',' | ':'))))
}

/// What bots were asked about a session: what still runs and the answers nobody put away, the oldest first.
pub fn asked_about<'a>(view: &'a View, session: &str) -> Vec<&'a Job> {
    let mut asked: Vec<&Job> = view.jobs.iter().filter(|job| job.about == session && job.state != JobState::Suggested && (!job.state.ended() || job.unread)).collect();
    asked.sort_by_key(|job| job.created);
    asked
}

/// The unfinished `@name` before the cursor, for the list of members to pick from: where its `@` is, and what is
/// written of the name.
pub fn mention_at(text: &str, cursor: usize) -> Option<(usize, &str)> {
    let before = text.get(..cursor)?;
    let at = before.rfind('@')?;
    if before[..at].chars().next_back().is_some_and(char::is_alphanumeric) {
        return None;
    }
    let query = &before[at + 1..];
    (query.chars().count() <= 40 && !query.contains('\n')).then_some((at, query))
}

/// The zone named, this computer's for an empty or unknown name.
pub fn zone(name: &str) -> TimeZone {
    if name.is_empty() { TimeZone::system() } else { TimeZone::get(name).unwrap_or_else(|_| TimeZone::system()) }
}

fn at_in(at: u64, zone: &TimeZone) -> jiff::Zoned {
    Timestamp::from_millisecond(at as i64).unwrap_or(Timestamp::UNIX_EPOCH).to_zoned(zone.clone())
}

/// The day a time falls on in `zone`.
pub fn day_in(at: u64, zone: &TimeZone) -> civil::Date {
    at_in(at, zone).date()
}

/// The hour and minute in `zone`, as the language `tag` writes them: `09:00 AM`, `09:00`.
pub fn time_in(at: u64, zone: &TimeZone, tag: &str) -> String {
    let time = at_in(at, zone).time();
    let (language, region) = tag.split_once('-').unwrap_or((tag, ""));
    if language != "ko" && (language != "en" || ["GB", "IE"].contains(&region)) {
        return format!("{:02}:{:02}", time.hour(), time.minute());
    }
    let digits = format!("{:02}:{:02}", (time.hour() + 11) % 12 + 1, time.minute());
    match (language, time.hour() >= 12) {
        ("ko", false) => format!("오전 {digits}"),
        ("ko", true) => format!("오후 {digits}"),
        (_, false) => digits + " AM",
        (_, true) => digits + " PM",
    }
}

/// The seven days of the week `ahead` weeks after the day of `from`, by the calendar: a clock change loses none.
pub fn week(from: u64, zone: &TimeZone, ahead: i64) -> [civil::Date; 7] {
    let first = day_in(from, zone);
    std::array::from_fn(|index| first.checked_add((7 * ahead + index as i64).days()).unwrap_or(first))
}

#[cfg(test)]
#[path = "model_tests.rs"]
pub mod tests;
