//! An import from its files to the bot: what is kept of it, what it would change, what the user accepts, and how it is
//! taken back. The history sits beside the state in a file of its own, so a long one is not written again with every
//! batch that is read. Nothing the source did is done again: sending, permissions and sign-ins do not come along.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::analysis::{Analysis, FindingKind, Origin, Phase, Standing};
use super::import::{Completeness, Conversation, Package, Text, join};
use super::routines::{Routine, Status};
use super::{Access, Bot, BotState, Bots, Kind, Memory, Source, Version};
use crate::store::{read_json, write_json};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(default)]
pub struct Import {
    pub id: String,
    /// The bot it went to; empty before the first `apply`.
    pub bot: String,
    /// The bot in the source.
    pub source: String,
    pub name: String,
    pub role: String,
    pub instructions: String,
    pub memories: Vec<String>,
    pub skills: Vec<Text>,
    /// From the source's setup. Those only the conversations tell of are in `analysis`.
    pub routines: Vec<Routine>,
    /// By id, what the source said of a routine the user changed in `routines`.
    pub edited: HashMap<String, Routine>,
    pub skipped: Vec<String>,
    pub formats: Vec<String>,
    /// The conversations in the history file, without their messages.
    pub conversations: Vec<Found>,
    pub analysis: Analysis,
    /// An agent reads the history now. It goes on after a restart.
    pub running: bool,
    /// The agent that reads it; empty for the default one.
    pub command: Vec<String>,
    pub applied: Option<Applied>,
    /// The scheduled tasks an undo left because the user changed them: theirs now, whatever comes after.
    pub kept: Vec<String>,
    pub created: u64,
    pub updated: u64,
}

/// What an import wrote, so it can be taken back and a second one sees what the user changed since.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(default)]
pub struct Applied {
    pub at: u64,
    /// The import made the bot.
    pub made: bool,
    /// The profile before the first import, and as the import left it.
    pub role: (String, String),
    pub instructions: (String, String),
    /// By routine.
    pub tasks: HashMap<String, Placed>,
    pub undone: bool,
}

/// The scheduled task a routine became.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(default)]
pub struct Placed {
    pub task: String,
    /// The task with all its settings as the import wrote it: another one now is the user's.
    pub wrote: String,
    /// The routine's text it was made from.
    pub from: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum Section {
    Profile,
    Rule,
    Open,
    Summary,
    Procedure,
    Routine,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum Change {
    Add,
    Update,
    Same,
    /// The user changed it here since, or two things contradict each other.
    Conflict,
    /// The source took it back.
    Remove,
}

/// One line of the preview.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct Item {
    pub id: String,
    pub section: Section,
    pub change: Change,
    pub title: String,
    pub old: String,
    pub new: String,
    pub source: Source,
    pub why: String,
    /// Whether the preview starts with it chosen.
    pub chosen: bool,
}

/// A conversation as the list shows it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(default)]
pub struct Found {
    pub id: String,
    pub title: String,
    pub messages: u32,
    pub first: Option<u64>,
    pub last: Option<u64>,
    pub attachments: u32,
    pub completeness: Completeness,
    pub gaps: Vec<String>,
    pub source: String,
}

impl Found {
    pub fn of(conversation: &Conversation) -> Found {
        let times = || conversation.messages.iter().filter_map(|message| message.at);
        Found {
            id: conversation.id.clone(),
            title: conversation.title.clone(),
            messages: conversation.messages.len() as u32,
            first: times().min(),
            last: times().max(),
            attachments: conversation.messages.iter().map(|message| message.attachments.len() as u32).sum(),
            completeness: conversation.completeness,
            gaps: conversation.gaps.clone(),
            source: conversation.source.clone(),
        }
    }
}

pub fn folder(root: &Path, id: &str) -> PathBuf {
    root.join("bots").join("imports").join(id)
}

fn valid(id: &str) -> Result<(), String> {
    if !id.is_empty() && id.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'-') { Ok(()) } else { Err("The import no longer exists.".into()) }
}

pub fn load(root: &Path, id: &str) -> Result<Import, String> {
    valid(id)?;
    read_json(&folder(root, id).join("import.json"))?.ok_or_else(|| "The import no longer exists.".into())
}

pub fn save(root: &Path, import: &Import) -> Result<(), String> {
    valid(&import.id)?;
    let folder = folder(root, &import.id);
    std::fs::create_dir_all(&folder).map_err(|error| format!("Cannot create {}: {error}", folder.display()))?;
    write_json(&folder.join("import.json"), &serde_json::to_value(import).map_err(|error| error.to_string())?)
}

pub fn history(root: &Path, id: &str) -> Result<Vec<Conversation>, String> {
    valid(id)?;
    Ok(read_json(&folder(root, id).join("history.json"))?.unwrap_or_default())
}

pub fn save_history(root: &Path, id: &str, history: &[Conversation]) -> Result<(), String> {
    valid(id)?;
    let folder = folder(root, id);
    std::fs::create_dir_all(&folder).map_err(|error| format!("Cannot create {}: {error}", folder.display()))?;
    write_json(&folder.join("history.json"), &serde_json::to_value(history).map_err(|error| error.to_string())?)
}

pub fn all(root: &Path) -> Vec<Import> {
    let entries = std::fs::read_dir(root.join("bots").join("imports")).into_iter().flatten().flatten();
    let mut imports: Vec<Import> = entries.filter_map(|entry| load(root, &entry.file_name().to_string_lossy()).ok()).collect();
    imports.sort_by_key(|import| import.created);
    imports
}

/// Takes the chosen conversations of a package into `import`. Read again, it adds only what is new. Returns the
/// number of messages added.
pub fn take(import: &mut Import, history: &mut Vec<Conversation>, package: &Package, chosen: &[String], now: u64) -> usize {
    let mut added = 0;
    for conversation in package.conversations.iter().filter(|conversation| chosen.contains(&conversation.id)) {
        added += join(history, conversation.clone());
    }
    let set = |slot: &mut String, new: &str| {
        if !new.is_empty() {
            *slot = new.into();
        }
    };
    set(&mut import.source, &package.id);
    set(&mut import.name, &package.name);
    set(&mut import.role, &package.role);
    set(&mut import.instructions, &package.instructions);
    for memory in &package.memories {
        if !import.memories.contains(memory) {
            import.memories.push(memory.clone());
        }
    }
    for skill in &package.skills {
        match import.skills.iter_mut().find(|known| known.name == skill.name) {
            Some(known) => known.text.clone_from(&skill.text),
            None => import.skills.push(skill.clone()),
        }
    }
    for routine in identified(&package.routines) {
        match import.routines.iter_mut().find(|known| known.id == routine.id) {
            Some(known) => {
                *known = match import.edited.get_mut(&routine.id) {
                    Some(before) => rebased(known, &std::mem::replace(before, routine.clone()), routine),
                    None => routine,
                }
            }
            None => import.routines.push(routine),
        }
    }
    import.skipped.clone_from(&package.skipped);
    import.formats.clone_from(&package.formats);
    import.conversations = history.iter().map(Found::of).collect();
    import.analysis.extend(history);
    import.updated = now;
    added
}

/// The source's `new` routine with what the user changed since it said `before`. Where both changed the same field, the
/// source's word is taken: the preview shows it before it holds.
fn rebased(mine: &Routine, before: &Routine, new: Routine) -> Routine {
    let read = |routine: &Routine| serde_json::to_value(routine).unwrap_or_default();
    let (mine, before, mut merged) = (read(mine), read(before), read(&new));
    for (field, value) in merged.as_object_mut().into_iter().flatten() {
        if *value == before[field] {
            value.clone_from(&mine[field]);
        }
    }
    let mut merged: Routine = serde_json::from_value(merged).unwrap_or(new);
    merged.judge();
    merged
}

/// The routines of a package, each with an id of its own that is the same when the package is read again. A source may
/// give none.
fn identified(routines: &[Routine]) -> Vec<Routine> {
    let mut made: Vec<Routine> = Vec::new();
    for routine in routines {
        let slug: String = routine.name.to_lowercase().chars().map(|c| if c.is_alphanumeric() { c } else { '-' }).collect();
        let base = if routine.id.is_empty() { format!("named-{slug}") } else { routine.id.clone() };
        let id = (1..).map(|n| if n == 1 { base.clone() } else { format!("{base}-{n}") }).find(|id| !made.iter().any(|other| other.id == *id)).expect("one of endless ids is free");
        made.push(Routine { id, ..routine.clone() });
    }
    made
}

impl Import {
    /// Takes the user's words for a routine. What the source said is kept beside them, so a newer export does not undo them.
    pub fn edit(&mut self, mut routine: Routine) {
        routine.judge();
        match self.routines.iter_mut().find(|known| known.id == routine.id) {
            Some(known) => {
                self.edited.entry(routine.id.clone()).or_insert_with(|| known.clone());
                *known = routine;
            }
            None => self.routines.push(routine),
        }
    }

    /// The source's setup first; what the conversations say fills what it leaves open.
    pub fn all_routines(&self) -> Vec<Routine> {
        let mut all = self.routines.clone();
        for told in &self.analysis.routines {
            match all.iter_mut().find(|routine| routine.id == told.id || routine.name.eq_ignore_ascii_case(&told.name)) {
                Some(routine) => {
                    let fill = |slot: &mut String, new: &str| {
                        if slot.is_empty() {
                            *slot = new.into();
                        }
                    };
                    fill(&mut routine.conditions, &told.conditions);
                    fill(&mut routine.output, &told.output);
                    fill(&mut routine.approvals, &told.approvals);
                    fill(&mut routine.on_error, &told.on_error);
                    fill(&mut routine.steps, &told.steps);
                    for (slot, new) in [(&mut routine.performers, &told.performers), (&mut routine.tools, &told.tools), (&mut routine.recipients, &told.recipients)] {
                        if slot.is_empty() {
                            slot.clone_from(new);
                        }
                    }
                    routine.sources.clone_from(&told.sources);
                    routine.conversation.clone_from(&told.conversation);
                }
                None => all.push(told.clone()),
            }
        }
        for routine in &mut all {
            routine.judge();
        }
        all
    }

    fn memory_id(&self, part: &str) -> String {
        format!("{}-{part}", self.id)
    }

    /// What applying it to `bot` would change; `None` for a new one. `tasks` are the texts of this import's scheduled
    /// tasks as they are now, by routine, and whether the user changed them.
    pub fn plan(&self, bots: &Bots, bot: Option<&str>, tasks: &HashMap<String, (String, bool)>) -> Result<Vec<Item>, String> {
        let bot = bot.map(|id| bots.bot(id)).transpose()?;
        let mut items = Vec::new();
        let applied = self.applied.as_ref().filter(|applied| !applied.undone);
        let profiles = [
            ("role", "Role", &self.role, bot.map(|bot| bot.role.as_str()), applied.map(|applied| applied.role.1.as_str())),
            ("instructions", "Instructions", &self.instructions, bot.map(|bot| bot.instructions.as_str()), applied.map(|applied| applied.instructions.1.as_str())),
        ];
        for (id, title, new, old, wrote) in profiles {
            if new.is_empty() {
                continue;
            }
            let old = old.unwrap_or_default();
            let mine = old.is_empty() || wrote == Some(old);
            let change = if old == new {
                Change::Same
            } else if old.is_empty() {
                Change::Add
            } else if mine {
                Change::Update
            } else {
                Change::Conflict
            };
            let why = if change == Change::Conflict { "The bot already has its own text. Choosing this replaces it." } else { "" };
            items.push(Item {
                id: id.into(),
                section: Section::Profile,
                change,
                title: title.into(),
                old: old.into(),
                new: new.clone(),
                source: Source::default(),
                why: why.into(),
                chosen: mine && old != new,
            });
        }
        for memory in self.wanted() {
            let saved = bots.memories.iter().find(|saved| part_of(saved) == memory.id && bot.is_some_and(|bot| saved.bot == bot.id));
            let version = &memory.versions[0];
            let last = saved.and_then(|saved| saved.versions.last());
            let old = last.map(|last| last.text.clone()).unwrap_or_default();
            let edited = last.is_some_and(|last| last.by_user);
            let removed_here = edited && old.is_empty();
            let change = match last {
                None => Change::Add,
                Some(_) if old == version.text => Change::Same,
                Some(_) if edited => Change::Conflict,
                Some(_) if old.is_empty() => Change::Add,
                Some(_) => Change::Update,
            };
            let finding = self.analysis.findings.iter().find(|finding| memory.id == self.memory_id(&finding.id));
            let mut why = match (change, finding.map(|finding| finding.origin)) {
                (Change::Conflict, _) if removed_here => "You removed this here.".to_string(),
                (Change::Conflict, _) => "You changed this here. Your text stays unless you choose this one.".to_string(),
                (_, Some(Origin::Bot)) => "The bot proposed it; the user did not confirm it.".to_string(),
                (_, Some(Origin::Inferred)) => "Read from repeated behavior; nobody said it.".to_string(),
                _ => String::new(),
            };
            let conflicts = finding.map(|finding| finding.conflicts.clone()).unwrap_or_default();
            if !conflicts.is_empty() {
                let texts: Vec<&str> = self.analysis.findings.iter().filter(|other| conflicts.contains(&other.id)).map(|other| other.text.as_str()).collect();
                why = format!("Contradicts: {}", texts.join(" / "));
            }
            let section = match memory.kind {
                Kind::Open => Section::Open,
                Kind::Summary => Section::Summary,
                Kind::Procedure => Section::Procedure,
                Kind::Rule | Kind::Fact => Section::Rule,
            };
            let sure = finding.is_none_or(|finding| matches!(finding.origin, Origin::User)) && conflicts.is_empty();
            let change = if conflicts.is_empty() || change == Change::Same { change } else { Change::Conflict };
            items.push(Item {
                id: memory.id.clone(),
                section,
                change,
                title: memory.title.clone(),
                old,
                new: version.text.clone(),
                source: version.source.clone(),
                why,
                chosen: sure && !edited && matches!(change, Change::Add | Change::Update),
            });
        }
        // What the import brought before and the source no longer holds to.
        let wanted: Vec<String> = self.wanted().into_iter().map(|memory| memory.id).collect();
        for saved in bots.memories.iter().filter(|saved| saved.import == self.id && !wanted.iter().any(|id| id == part_of(saved)) && bot.is_some_and(|bot| saved.bot == bot.id)) {
            let Some(version) = saved.current() else { continue };
            let finding = self.analysis.findings.iter().find(|finding| part_of(saved) == self.memory_id(&finding.id));
            let why = match finding.map(|finding| finding.standing) {
                Some(Standing::Replaced) => "A later message replaced it.",
                Some(Standing::Withdrawn) => "It was taken back or finished later.",
                _ => "The source no longer has it.",
            };
            items.push(Item {
                id: part_of(saved).into(),
                section: Section::Rule,
                change: if version.by_user { Change::Conflict } else { Change::Remove },
                title: saved.title.clone(),
                old: version.text.clone(),
                new: String::new(),
                source: version.source.clone(),
                why: why.into(),
                chosen: !version.by_user,
            });
        }
        for routine in self.all_routines() {
            let new = routine.prompt();
            let (change, old) = match applied.and_then(|applied| applied.tasks.get(&routine.id)) {
                None => (Change::Add, String::new()),
                Some(placed) => match tasks.get(&routine.id) {
                    None => (Change::Conflict, String::new()),
                    Some((now, true)) => (Change::Conflict, now.clone()),
                    Some((now, false)) if placed.from == routine.text() => (Change::Same, now.clone()),
                    Some((now, false)) => (Change::Update, now.clone()),
                },
            };
            let mut why = routine.why.join(" ");
            if change == Change::Conflict {
                why = format!("You changed or deleted this routine here. {why}");
            }
            items.push(Item {
                id: format!("routine:{}", routine.id),
                section: Section::Routine,
                change,
                title: routine.name.clone(),
                old,
                new,
                source: Source { conversation: routine.conversation.clone(), message: routine.sources.first().cloned().unwrap_or_default(), ..Source::default() },
                why,
                chosen: matches!(change, Change::Add | Change::Update) && routine.status == Status::Restored,
            });
        }
        Ok(items)
    }

    /// The memories this import stands for now, each with one version and without a bot.
    fn wanted(&self) -> Vec<Memory> {
        let made = |part: &str, kind: Kind, title: &str, text: String, source: Source| Memory {
            id: self.memory_id(part),
            kind,
            title: title.into(),
            versions: vec![Version { text, source, ..Version::default() }],
            import: self.id.clone(),
            ..Memory::default()
        };
        let mut wanted = Vec::new();
        for (index, text) in self.memories.iter().enumerate() {
            wanted.push(made(&format!("memory{index}"), Kind::Fact, "", text.clone(), Source::default()));
        }
        for skill in self.skills.iter().filter(|skill| !skill.text.trim().is_empty()) {
            let part: String = skill.name.chars().map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '-' }).collect();
            wanted.push(made(&format!("skill-{part}"), Kind::Procedure, &skill.name, skill.text.clone(), Source::default()));
        }
        for finding in self.analysis.findings.iter().filter(|finding| finding.carries()) {
            let kind = match finding.kind {
                FindingKind::Open | FindingKind::Commitment => Kind::Open,
                FindingKind::Decision => Kind::Fact,
                _ => Kind::Rule,
            };
            let mut text = finding.text.clone();
            for (name, value) in [("Applies to", &finding.scope), ("Except", &finding.exceptions)] {
                if !value.is_empty() {
                    text.push_str(&format!(" {name}: {value}."));
                }
            }
            if finding.priority == "high" {
                text.push_str(" This comes first.");
            }
            wanted.push(made(&finding.id, kind, "", text, Source { conversation: finding.conversation.clone(), message: finding.sources.last().cloned().unwrap_or_default(), ..Source::default() }));
        }
        if !self.analysis.summary.is_empty() {
            let next = if self.analysis.next_step.is_empty() { String::new() } else { format!("\nNext step: {}", self.analysis.next_step) };
            wanted.push(made("summary", Kind::Summary, "", format!("{}{next}", self.analysis.summary), Source::default()));
        }
        wanted
    }

    /// Writes the chosen items to `bot`, which is made when it does not exist, and returns the chosen routines for the
    /// caller to make tasks of, switched off. The state is the caller's to save.
    pub fn apply(&mut self, bots: &mut Bots, bot: &str, chosen: &[String], now: u64) -> Result<Vec<Routine>, String> {
        if self.running {
            return Err("The history is still being read. Pause the reading or wait for it.".into());
        }
        if !self.bot.is_empty() && self.bot != bot && self.applied.as_ref().is_some_and(|applied| !applied.undone) {
            return Err("This import went to another bot. Undo it there first.".into());
        }
        let picked = |id: &str| chosen.iter().any(|chosen| chosen == id);
        let made = bots.bot(bot).is_err();
        if made {
            let base = if self.name.trim().is_empty() { "Imported bot" } else { self.name.trim() };
            let name = bots.free_name(base, "");
            let avatar = bot.bytes().fold(7u32, |hash, byte| hash.wrapping_mul(31).wrapping_add(u32::from(byte)));
            bots.save(Bot { id: bot.into(), name, avatar, access: Access::None, ..Bot::default() }, now)?;
        }
        let mut profile = bots.bot(bot)?.clone();
        let mut applied = self.applied.take().filter(|applied| !applied.undone).unwrap_or_else(|| Applied {
            made,
            role: (profile.role.clone(), profile.role.clone()),
            instructions: (profile.instructions.clone(), profile.instructions.clone()),
            ..Applied::default()
        });
        if picked("role") {
            profile.role.clone_from(&self.role);
            applied.role.1.clone_from(&self.role);
        }
        if picked("instructions") {
            profile.instructions.clone_from(&self.instructions);
            applied.instructions.1.clone_from(&self.instructions);
        }
        bots.save(profile, now)?;
        let wanted = self.wanted();
        for memory in wanted.iter().filter(|memory| picked(&memory.id)) {
            let version = Version { at: now, ..memory.versions[0].clone() };
            let mine = bots.memories.iter().find(|saved| saved.bot == bot && part_of(saved) == memory.id);
            if mine.is_some_and(|saved| saved.current().is_some_and(|current| current.text == version.text)) {
                continue;
            }
            // What an import that was undone left with another bot stays there, so this one's gets an id with its bot.
            let id = match mine {
                Some(saved) => saved.id.clone(),
                None if bots.memories.iter().any(|saved| saved.id == memory.id) => format!("{}-{bot}", memory.id),
                None => memory.id.clone(),
            };
            bots.remember(Memory { id, bot: bot.into(), ..memory.clone() }, version)?;
        }
        for saved in bots.memories.iter_mut().filter(|saved| saved.import == self.id && saved.bot == bot && picked(part_of(saved)) && !wanted.iter().any(|memory| memory.id == part_of(saved))) {
            saved.versions.push(Version { at: now, ..Version::default() });
        }
        applied.at = now;
        (self.bot, self.updated, self.applied) = (bot.into(), now, Some(applied));
        Ok(self.all_routines().into_iter().filter(|routine| picked(&format!("routine:{}", routine.id)) && routine.status == Status::Restored).collect())
    }

    /// Takes the import back: what the user wrote or changed since stays, and so does all history. Returns the
    /// scheduled tasks to delete. `kept`: some of its tasks stay, so the bot that runs them must stay too.
    pub fn undo(&mut self, bots: &mut Bots, kept: bool, now: u64) -> Result<Vec<String>, String> {
        let applied = self.applied.as_mut().filter(|applied| !applied.undone).ok_or("This import is not in effect.")?;
        for memory in bots.memories.iter_mut().filter(|memory| memory.import == self.id) {
            if memory.current().is_some_and(|version| !version.by_user) {
                memory.versions.push(Version { at: now, ..Version::default() });
            }
        }
        if let Ok(bot) = bots.bot(&self.bot) {
            let mut bot = bot.clone();
            for (field, (before, wrote)) in [(&mut bot.role, &applied.role), (&mut bot.instructions, &applied.instructions)] {
                if field == wrote {
                    field.clone_from(before);
                }
            }
            let id = bot.id.clone();
            bots.save(bot, now)?;
            // A bot the import made stays in the archive with its conversations.
            if applied.made && !kept {
                bots.set_state(&id, BotState::Archived, now)?;
            }
        }
        (applied.undone, self.updated) = (true, now);
        Ok(std::mem::take(&mut applied.tasks).into_values().map(|placed| placed.task).collect())
    }

    /// Whether the reading is over and its result may be applied.
    pub fn is_read(&self) -> bool {
        self.analysis.phase == Phase::Done
    }
}

/// The id a memory of an import has in its plans, whichever bot it is with.
fn part_of(saved: &Memory) -> &str {
    saved.id.strip_suffix(saved.bot.as_str()).and_then(|id| id.strip_suffix('-')).filter(|_| !saved.bot.is_empty()).unwrap_or(&saved.id)
}

impl Routine {
    /// What a scheduled task made of it says, to tell whether the user changed the task.
    pub fn text(&self) -> String {
        format!("{}\n{} {}\n{}", self.name, self.schedule, self.time_zone, self.prompt())
    }
}

/// A message found in the history of an import.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct Hit {
    pub import: String,
    pub conversation: String,
    pub title: String,
    pub message: String,
    pub author: String,
    pub at: Option<u64>,
    pub text: String,
}

/// The messages of `bot`'s imported conversations that hold every word of `query`, newest first.
pub fn search(root: &Path, bot: &str, query: &str, limit: usize) -> Vec<Hit> {
    let words: Vec<String> = query.to_lowercase().split_whitespace().map(String::from).collect();
    if words.is_empty() {
        return Vec::new();
    }
    let mut hits = Vec::new();
    for import in all(root).into_iter().filter(|import| import.bot == bot) {
        for conversation in history(root, &import.id).unwrap_or_default() {
            for message in &conversation.messages {
                let lower = message.text.to_lowercase();
                if !words.iter().all(|word| lower.contains(word)) {
                    continue;
                }
                let at = lower.find(&words[0]).unwrap_or(0);
                let from = message.text.floor_char_boundary(at.saturating_sub(120).min(message.text.len()));
                hits.push(Hit {
                    import: import.id.clone(),
                    conversation: conversation.id.clone(),
                    title: conversation.title.clone(),
                    message: message.id.clone(),
                    author: message.author.clone(),
                    at: message.at,
                    text: message.text[from..].chars().take(400).collect(),
                });
            }
        }
    }
    hits.sort_by_key(|hit| std::cmp::Reverse(hit.at));
    hits.truncate(limit);
    hits
}

#[cfg(test)]
mod tests {
    use super::super::analysis::tests::{read_all, sample};
    use super::*;

    fn imported() -> (Import, Vec<Conversation>) {
        let (package, _) = sample();
        let mut import = Import { id: "i1".into(), ..Import::default() };
        let mut history = Vec::new();
        let chosen: Vec<String> = package.conversations.iter().map(|one| one.id.clone()).collect();
        assert_eq!(take(&mut import, &mut history, &package, &chosen, 1), 160);
        assert_eq!(take(&mut import, &mut history, &package, &chosen, 2), 0);
        read_all(&mut import.analysis, &history);
        (import, history)
    }

    fn chosen(items: &[Item]) -> Vec<String> {
        items.iter().filter(|item| item.chosen).map(|item| item.id.clone()).collect()
    }

    fn none() -> HashMap<String, (String, bool)> {
        HashMap::new()
    }

    #[test]
    fn a_new_bot_goes_by_what_was_accepted_and_names_the_original_message() {
        let (mut import, _) = imported();
        let mut bots = Bots::default();
        let items = import.plan(&bots, None, &none()).unwrap();
        assert!(bots == Bots::default(), "a preview changes nothing");
        let idea = items.iter().find(|item| item.new.contains("public blog")).unwrap();
        assert!(!idea.chosen && idea.why.contains("did not confirm"));
        let routines = import.apply(&mut bots, "b1", &chosen(&items), 5).unwrap();
        let names: Vec<_> = routines.iter().map(|routine| (routine.name.as_str(), routine.status)).collect();
        assert_eq!(names, [("Friday report", Status::Restored)], "one without a zone waits for it, one this app cannot run stays out");
        assert!(routines[0].schedule == "0 15 * * 5" && routines[0].output == "Three parts", "the setup's schedule holds; the messages add what it leaves open");
        let bot = bots.bot("b1").unwrap();
        assert_eq!((bot.name.as_str(), bot.access, bot.account.as_str()), ("Scribe", Access::None, ""), "no permission comes along");
        let brief = bots.brief("b1", "").unwrap();
        assert!(brief.contains("every Friday") && !brief.contains("every Monday") && !brief.contains("capital letters"));
        assert!(brief.contains("# Open matters") && brief.contains("Screenshots for the 2.4 notes are missing. (source: imported conversation") && brief.contains("message 152"), "{brief}");
    }

    #[test]
    fn a_second_import_keeps_local_edits_and_adds_nothing_twice() {
        let (mut import, _) = imported();
        let mut bots = Bots::default();
        let items = import.plan(&bots, None, &none()).unwrap();
        let routines = import.apply(&mut bots, "b1", &chosen(&items), 5).unwrap();
        for routine in &routines {
            import.applied.as_mut().unwrap().tasks.insert(routine.id.clone(), Placed { task: format!("t-{}", routine.id), wrote: routine.text(), from: routine.text() });
        }
        let mut tasks: HashMap<String, (String, bool)> = routines.iter().map(|routine| (routine.id.clone(), (routine.text(), false))).collect();
        let again = import.plan(&bots, Some("b1"), &tasks).unwrap();
        assert!(chosen(&again).is_empty(), "{again:#?}");
        let friday = bots.memories.iter().find(|memory| memory.current().unwrap().text.contains("Friday")).unwrap().clone();
        bots.remember(friday.clone(), Version { text: "Send it on Thursday.".into(), by_user: true, ..Version::default() }).unwrap();
        let mut profile = bots.bot("b1").unwrap().clone();
        profile.instructions = "Mine.".into();
        bots.save(profile, 6).unwrap();
        tasks.insert(routines[0].id.clone(), ("changed by hand".into(), true));
        let again = import.plan(&bots, Some("b1"), &tasks).unwrap();
        let conflicts: Vec<_> = again.iter().filter(|item| item.change == Change::Conflict).map(|item| item.id.clone()).collect();
        assert_eq!(conflicts, ["instructions".to_string(), friday.id.clone(), format!("routine:{}", routines[0].id)]);
        let count = bots.memories.len();
        import.apply(&mut bots, "b1", &chosen(&again), 7).unwrap();
        assert_eq!((bots.memories.len(), bots.bot("b1").unwrap().instructions.as_str()), (count, "Mine."));
        assert!(bots.brief("b1", "").unwrap().contains("Thursday"));
    }

    #[test]
    fn a_routine_the_user_filled_in_stays_so_when_the_source_is_read_again() {
        let routine = |time_zone: &str, steps: &str| {
            let mut routine = Routine {
                id: "a2".into(),
                name: "Digest".into(),
                when: super::super::routines::When::Cron,
                schedule: "0 8 * * 1-5".into(),
                time_zone: time_zone.into(),
                steps: steps.into(),
                ..Routine::default()
            };
            routine.judge();
            routine
        };
        let (mut import, mut history) = (Import::default(), Vec::new());
        let mut read = |import: &mut Import, steps: &str, zone: &str| take(import, &mut history, &Package { routines: vec![routine(zone, steps)], ..Package::default() }, &[], 1);
        read(&mut import, "Sum up.", "");
        assert_eq!(import.routines[0].status, Status::NeedsInput);
        import.edit(routine("Europe/Warsaw", "Sum up."));
        for _ in 0..2 {
            read(&mut import, "Sum up.", "");
            assert_eq!(import.routines, [routine("Europe/Warsaw", "Sum up.")], "the same export again");
        }
        read(&mut import, "Sum up in three lines.", "");
        assert_eq!(import.routines, [routine("Europe/Warsaw", "Sum up in three lines.")], "the source changed something else");
        read(&mut import, "Sum up in three lines.", "Asia/Tokyo");
        assert_eq!(import.routines, [routine("Asia/Tokyo", "Sum up in three lines.")], "the source names the zone now");
        // One the user did not touch follows the source.
        let mut import = Import::default();
        read(&mut import, "Sum up.", "Asia/Tokyo");
        read(&mut import, "Sum up.", "");
        assert_eq!(import.routines, [routine("", "Sum up.")]);
        assert!(import.edited.is_empty());
    }

    #[test]
    fn an_undone_import_goes_to_another_bot_and_leaves_the_first_one_alone() {
        let (mut import, _) = imported();
        let mut bots = Bots::default();
        let picked = chosen(&import.plan(&bots, None, &none()).unwrap());
        import.apply(&mut bots, "b1", &picked, 5).unwrap();
        import.undo(&mut bots, false, 6).unwrap();
        let picked = chosen(&import.plan(&bots, None, &none()).unwrap());
        import.apply(&mut bots, "b2", &picked, 7).unwrap();
        assert!(bots.brief("b2", "").unwrap().contains("every Friday") && !bots.brief("b1", "").unwrap().contains("every Friday"));
        assert!(bots.memories.iter().any(|memory| memory.bot == "b1" && memory.versions.len() > 1), "the first bot keeps its history");
        // Back to the first one, whose rule the user wrote anew: it is known there still.
        import.undo(&mut bots, false, 8).unwrap();
        let rule = bots.memories.iter().position(|memory| memory.bot == "b1" && memory.versions.iter().any(|version| version.text.contains("every Friday"))).unwrap();
        bots.memories[rule].versions.push(Version { text: "Every Thursday.".into(), by_user: true, at: 9, ..Version::default() });
        let id = bots.memories[rule].id.clone();
        let items = import.plan(&bots, Some("b1"), &none()).unwrap();
        let item = items.iter().find(|item| item.id == id).unwrap();
        assert!(item.change == Change::Conflict && !item.chosen);
        let items = import.plan(&bots, Some("b2"), &none()).unwrap();
        assert!(items.iter().any(|item| item.id == id && item.change == Change::Add), "the second bot's own id is the same part");
    }

    #[test]
    fn a_bot_whose_routine_stays_is_not_put_away() {
        for (kept, state) in [(false, BotState::Archived), (true, BotState::Active)] {
            let (mut import, _) = imported();
            let mut bots = Bots::default();
            let picked = chosen(&import.plan(&bots, None, &none()).unwrap());
            import.apply(&mut bots, "b1", &picked, 5).unwrap();
            import.undo(&mut bots, kept, 6).unwrap();
            assert_eq!(bots.bot("b1").unwrap().state, state);
        }
    }

    #[test]
    fn routines_without_an_id_stay_apart() {
        let routine = |id: &str, name: &str| Routine { id: id.into(), name: name.into(), ..Routine::default() };
        let package = Package { routines: vec![routine("", "Digest"), routine("", "Report"), routine("", "Digest"), routine("x", "One"), routine("x", "Two")], ..Package::default() };
        let mut import = Import::default();
        take(&mut import, &mut Vec::new(), &package, &[], 1);
        take(&mut import, &mut Vec::new(), &package, &[], 2);
        let ids: Vec<&str> = import.routines.iter().map(|routine| routine.id.as_str()).collect();
        assert_eq!(ids, ["named-digest", "named-report", "named-digest-2", "x", "x-2"]);
    }

    #[test]
    fn a_rule_the_source_took_back_later_is_offered_for_removal() {
        let (mut import, _) = imported();
        let mut bots = Bots::default();
        let items = import.plan(&bots, None, &none()).unwrap();
        import.apply(&mut bots, "b1", &chosen(&items), 5).unwrap();
        import.analysis.findings.iter_mut().find(|finding| finding.text.contains("Never merge")).unwrap().standing = Standing::Withdrawn;
        let items = import.plan(&bots, Some("b1"), &none()).unwrap();
        let gone = items.iter().find(|item| item.change == Change::Remove).unwrap();
        assert!(gone.old.contains("Never merge") && gone.why.contains("taken back"));
        import.apply(&mut bots, "b1", std::slice::from_ref(&gone.id), 6).unwrap();
        assert!(!bots.brief("b1", "").unwrap().contains("Never merge"));
    }

    #[test]
    fn undo_leaves_what_the_user_wrote_and_all_history() {
        let root = super::super::import::tests::scratch("plan");
        let (mut import, history) = imported();
        save_history(&root, "i1", &history).unwrap();
        let mut bots = Bots::default();
        bots.save(Bot { id: "b1".into(), name: "Mine".into(), instructions: "Before.".into(), ..Bot::default() }, 1).unwrap();
        let own = Memory { id: "own".into(), bot: "b1".into(), ..Memory::default() };
        bots.remember(own, Version { text: "Own rule.".into(), by_user: true, ..Version::default() }).unwrap();
        let mut picked = chosen(&import.plan(&bots, Some("b1"), &none()).unwrap());
        assert!(!picked.contains(&"instructions".to_string()), "the bot has its own");
        picked.push("instructions".into());
        import.apply(&mut bots, "b1", &picked, 5).unwrap();
        import.applied.as_mut().unwrap().tasks.insert("a1".into(), Placed { task: "t1".into(), ..Placed::default() });
        save(&root, &import).unwrap();
        let mut import = load(&root, "i1").unwrap();
        assert_eq!(import.undo(&mut bots, false, 6).unwrap(), ["t1"]);
        assert!(import.undo(&mut bots, false, 7).is_err(), "once");
        save(&root, &import).unwrap();
        let brief = bots.brief("b1", "").unwrap();
        assert!(brief.contains("Before.") && brief.contains("Own rule.") && !brief.contains("Friday"), "{brief}");
        let hits = search(&root, "b1", "correction friday", 5);
        assert_eq!((hits.len(), hits[0].message.as_str()), (1, "118"), "the old conversation is still found");
        assert!(load(&root, "../x").is_err());
    }
}
