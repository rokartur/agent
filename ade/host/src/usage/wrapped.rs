//! What `/wrapped` tells about a year (T3 Code's `WrappedService.ts`, MIT): when things happened in this computer's
//! threads, from the session logs, the Agent CLI's journals and the prices Usage reads. The page counts. Nothing is
//! sent from the computer, and no prompt, title, path or unlisted model name leaves this module.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Mutex;

use ade_core::cli_journal;
use ade_core::event::{self, Event, Record};
use ade_core::store::{self, Section, SessionMeta, Store};
use serde::{Deserialize, Serialize};

use super::{CustomPrice, Entry, Journal, Paths, Price, Rec, ade_recs, agent_id, check, cost, custom_cost, dedup, load_catalog, price, rfc3339_ms, root_of, scan_cli};
use crate::shell::State;

const QUARTER_HOUR_MS: u64 = 15 * 60 * 1000;

/// The models Wrapped may name, as T3 Code's `model-manifest.json` and the launches in `wrapped/everyone.ts` list
/// them. People share Wrapped, and a sign-in can list a model that is not public yet.
const PUBLIC_MODELS: &[&str] = &[
    "claude-fable-5",
    "claude-fable-5-1",
    "claude-fable-5-2",
    "claude-haiku-4-5",
    "claude-haiku-5-5",
    "claude-opus-4-5",
    "claude-opus-4-6",
    "claude-opus-4-7",
    "claude-opus-4-8",
    "claude-opus-5",
    "claude-opus-5-5",
    "claude-opus-5-6",
    "claude-sonnet-4-6",
    "claude-sonnet-5",
    "claude-sonnet-5-5",
    "claude-sonnet-5-6",
    "fable",
    "gemini-3-1-pro",
    "gemini-3-6-flash",
    "gemini-3-7-flash",
    "gemini-3-8-flash",
    "gemini-4-argon",
    "gemini-4-carbon",
    "gemini-4-neon",
    "gpt-5-3-codex-spark",
    "gpt-5-4-mini",
    "gpt-5-5",
    "gpt-5-6-luna",
    "gpt-5-6-sol",
    "gpt-5-6-terra",
    "gpt-6-1-sol",
    "gpt-6-1-terra",
    "gpt-6-2-astra",
    "gpt-6-2-sol",
    "gpt-6-3-astra",
    "gpt-6-astra",
    "gpt-6-luna",
    "gpt-6-sol",
    "haiku",
    "opus",
    "sonnet",
];

#[derive(Debug, Clone, Deserialize, specta::Type)]
pub struct WrappedInput {
    pub since: u64,
    pub until: u64,
    /// Turns are listed from here on: only the comparisons and the last weeks' slides use them.
    pub compared_from: u64,
    /// As in `UsageSummaryInput`, so the money is what Usage shows.
    pub aliases: Option<HashMap<String, String>>,
    pub prices: Option<HashMap<String, CustomPrice>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum WrappedFamily {
    Claude,
    Codex,
    Gemini,
    Cursor,
    Opencode,
    Kiro,
    Muse,
    Pi,
    Fx,
    Other,
}

#[derive(Debug, Clone, PartialEq, Serialize, specta::Type)]
pub struct WrappedModel {
    pub name: String,
    pub family: WrappedFamily,
}

/// `thread`, `model`, `from` and `to` are indexes into `threads` and `models`.
#[derive(Debug, Clone, PartialEq, Serialize, specta::Type)]
pub struct WrappedPrompt {
    pub thread: u32,
    pub at: u64,
    pub family: WrappedFamily,
    pub model: Option<u32>,
    /// A slash command, which a button can send too. It counts only in the comparisons.
    pub command: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, specta::Type)]
pub struct WrappedTask {
    pub thread: u32,
    pub at: u64,
    pub from: Option<u32>,
    pub to: Option<u32>,
}

/// Dollars of one thread and model in the quarter of an hour that starts at `at`.
#[derive(Debug, Clone, PartialEq, Serialize, specta::Type)]
pub struct WrappedSpend {
    pub thread: u32,
    pub model: Option<u32>,
    pub at: u64,
    pub usd: f64,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, specta::Type)]
pub struct WrappedHistory {
    pub threads: Vec<String>,
    pub models: Vec<WrappedModel>,
    pub prompts: Vec<WrappedPrompt>,
    /// Thread and when it was settled.
    pub settled: Vec<(u32, u64)>,
    /// Thread, start and end.
    pub turns: Vec<(u32, u64, u64)>,
    pub tasks: Vec<WrappedTask>,
    pub spend: Vec<WrappedSpend>,
    /// Threads whose log could not be read.
    pub unread: u32,
}

/// The year as it is built: the history and where each thread and model is in it.
struct Year<'a> {
    catalog: &'a [Entry],
    history: WrappedHistory,
    threads: HashMap<String, u32>,
    models: HashMap<String, Option<u32>>,
}

impl Year<'_> {
    fn thread(&mut self, id: &str) -> u32 {
        *self.threads.entry(id.to_string()).or_insert_with(|| {
            self.history.threads.push(id.to_string());
            self.history.threads.len() as u32 - 1
        })
    }

    fn model(&mut self, provider: &str, id: &str) -> Option<u32> {
        if let Some(known) = self.models.get(id) {
            return *known;
        }
        let index = public_name(self.catalog, id).map(|name| {
            let models = &mut self.history.models;
            models.iter().position(|model| model.name == name).unwrap_or_else(|| {
                models.push(WrappedModel { name, family: family_of(provider, id) });
                models.len() - 1
            }) as u32
        });
        self.models.insert(id.to_string(), index);
        index
    }
}

/// One of the user's prompts and the model it went to.
struct Sent {
    at: u64,
    provider: String,
    model: String,
    command: bool,
}

/// What one thread's log or journal says about the year.
#[derive(Default)]
struct Told {
    sent: Vec<Sent>,
    turns: Vec<(u64, u64)>,
}

/// The names a model id can be listed under: without its vendor, context size, snapshot date and effort.
fn public_id(catalog: &[Entry], id: &str) -> Option<String> {
    let leaf = id.rsplit('/').next().unwrap_or(id).split(['[', ':']).next().unwrap_or_default().to_lowercase().replace('.', "-");
    let (base, last) = leaf.rsplit_once('-').unwrap_or((&leaf, ""));
    let dated = last.len() == 8 && last.bytes().all(|byte| byte.is_ascii_digit());
    let short = if dated || matches!(last, "minimal" | "low" | "medium" | "high" | "max") { base } else { &leaf };
    let listed = |name: &str| {
        PUBLIC_MODELS.contains(&name) || catalog.iter().any(|entry| entry.provider == "openrouter" && entry.id.rsplit('/').next().is_some_and(|listed| listed.to_lowercase().replace('.', "-") == name))
    };
    [leaf.as_str(), short].into_iter().find(|name| listed(name)).map(str::to_string)
}

/// "claude-opus-5-5" is "Opus 5.5" and "gpt-6.3-astra" is "GPT-6.3 Astra"; none for a model no public list has.
fn public_name(catalog: &[Entry], id: &str) -> Option<String> {
    let id = public_id(catalog, id)?;
    let mut words: Vec<String> = Vec::new();
    let mut after_number = false;
    for part in id.strip_prefix("claude-").unwrap_or(&id).split('-') {
        let number = part.bytes().all(|byte| byte.is_ascii_digit());
        match words.last_mut() {
            Some(last) if number && after_number => *last = format!("{last}.{part}"),
            _ if part == "gpt" => words.push("GPT".into()),
            _ => words.push(part.chars().take(1).flat_map(char::to_uppercase).chain(part.chars().skip(1)).collect()),
        }
        after_number = number;
    }
    let name = words.join(" ");
    Some(name.strip_prefix("GPT ").map_or(name.clone(), |rest| format!("GPT-{rest}")))
}

/// Who made the model, or for another lab's model the agent that ran it.
fn family_of(provider: &str, model: &str) -> WrappedFamily {
    let model = model.to_lowercase();
    let provider = provider.to_lowercase();
    let is = |words: &[&str]| words.iter().any(|word| model.contains(word));
    let ran = |words: &[&str]| words.iter().any(|word| provider.contains(word));
    match () {
        () if is(&["claude", "opus", "sonnet", "haiku", "fable"]) => WrappedFamily::Claude,
        () if is(&["gemini"]) => WrappedFamily::Gemini,
        () if is(&["gpt", "codex"]) => WrappedFamily::Codex,
        () if is(&["grok"]) => WrappedFamily::Cursor,
        () if is(&["muse"]) => WrappedFamily::Muse,
        () if ran(&["claude", "anthropic"]) => WrappedFamily::Claude,
        () if ran(&["codex", "openai"]) => WrappedFamily::Codex,
        () if ran(&["gemini", "antigravity"]) => WrappedFamily::Gemini,
        () if ran(&["cursor", "grok"]) => WrappedFamily::Cursor,
        () if ran(&["opencode"]) => WrappedFamily::Opencode,
        () if ran(&["kiro"]) => WrappedFamily::Kiro,
        () if ran(&["muse"]) => WrappedFamily::Muse,
        () if provider == "pi" || provider.starts_with("pi-") => WrappedFamily::Pi,
        () if provider == "fx" || provider.starts_with("fx-") => WrappedFamily::Fx,
        () => WrappedFamily::Other,
    }
}

/// `/model opus` as a whole message, and not a path such as `/Users/me/notes.md`.
fn is_command(text: &str, attachments: &[String]) -> bool {
    let Some(name) = text.trim().strip_prefix('/').and_then(|rest| rest.split_whitespace().next()) else { return false };
    attachments.is_empty() && name.chars().all(|c| c.is_alphanumeric() || matches!(c, '_' | ':' | '-'))
}

/// Another thread started this one with a prompt of its own.
fn is_task(meta: &SessionMeta) -> bool {
    !meta.parent.is_empty() && meta.forked_from.is_empty() && !meta.side
}

/// What `records`, already without what a rewind retired, say.
fn from_log(meta: &SessionMeta, records: &[Record]) -> Told {
    let provider = agent_id(&meta.command);
    let mut told = Told::default();
    let mut model = String::new();
    // A prompt after one of these was written by a schedule, a watch or the thread that started this one.
    let mut not_typed = is_task(meta);
    let mut started = None;
    for record in records {
        match &record.event {
            Event::Config { options } => {
                if let Some(option) = options.iter().find(|option| option.category == "model" || option.id == "model") {
                    model.clone_from(&option.current);
                }
            }
            Event::Woke { context: false, .. } => not_typed = true,
            Event::User { text, attachments } => {
                if !std::mem::take(&mut not_typed) && !crate::ipc::peers::from_agent(text) {
                    told.sent.push(Sent { at: record.at, provider: provider.clone(), model: model.clone(), command: is_command(text, attachments) });
                }
            }
            Event::TurnStart => started = Some(record.at),
            Event::TurnEnd { .. } => {
                not_typed = false;
                told.turns.extend(started.take().map(|from| (from, record.at)));
            }
            _ => {}
        }
    }
    told
}

fn from_journal(meta: &SessionMeta, asked: Vec<cli_journal::Asked>) -> Told {
    let mut told = Told::default();
    for (index, prompt) in asked.into_iter().enumerate().filter(|(_, prompt)| prompt.at > 0) {
        told.turns.push((prompt.at, prompt.until));
        if (index > 0 || !is_task(meta)) && !crate::ipc::peers::from_agent(&prompt.text) {
            told.sent.push(Sent { at: prompt.at, command: is_command(&prompt.text, &[]), provider: prompt.provider, model: prompt.model });
        }
    }
    told
}

/// When the thread was settled or archived.
fn settled_at(meta: &SessionMeta) -> Option<u64> {
    if meta.section == Section::Settled {
        return rfc3339_ms(meta.extra.get("sidebar")?.get("settledAt")?.as_str()?);
    }
    (meta.archived && meta.archived_at > 0).then_some(meta.archived_at)
}

fn history(paths: &Paths, input: &WrappedInput) -> WrappedHistory {
    let span = input.since..input.until;
    let catalog = load_catalog(&paths.catalog);
    let (mut journals, _) = scan_cli(&paths.cli_sessions, &paths.kept.cli, span.start, span.end);
    dedup(&mut journals);
    let with_replies: HashMap<&str, &Journal> = journals.iter().filter(|journal| !journal.recs.is_empty()).map(|journal| (journal.id.as_str(), journal)).collect();
    // A subagent's replies belong to the session that started it, as in Usage.
    let mut replies: HashMap<&str, Vec<&Rec>> = HashMap::new();
    for journal in &journals {
        replies.entry(root_of(&with_replies, journal)).or_default().extend(&journal.recs);
    }

    let typed: HashMap<&str, Price> = input.prices.iter().flatten().filter_map(|(id, rates)| Some((id.as_str(), rates.price()?))).collect();
    let dollars = |rec: &Rec| {
        let model = input.aliases.as_ref().and_then(|aliases| aliases.get(&rec.model)).filter(|id| !id.trim().is_empty()).unwrap_or(&rec.model);
        rec.billed.or_else(|| price(&catalog.entries, model).map(|price| cost(rec, price))).or_else(|| typed.get(model.as_str()).map(|price| custom_cost(rec, price)))
    };

    let mut year = Year { catalog: &catalog.entries, history: WrappedHistory::default(), threads: HashMap::new(), models: HashMap::new() };
    // The original first: a fork copies its history, and both would count it.
    let mut metas: Vec<&SessionMeta> = paths.metas.iter().filter(|meta| !meta.private && meta.remote_host().is_none() && meta.updated >= span.start).collect();
    metas.sort_by_key(|meta| !meta.forked_from.is_empty());
    let mut seen_prompts = HashSet::new();
    let mut seen_turns = HashSet::new();
    let mut seen_replies = HashSet::new();
    let mut last_model: HashMap<&str, Option<u32>> = HashMap::new();
    let mut last_end: HashMap<&str, u64> = HashMap::new();
    let mut spend: BTreeMap<(u32, Option<u32>, u64), f64> = BTreeMap::new();
    for meta in &metas {
        let Ok(records) = store::try_read_records(&paths.root.join("sessions").join(format!("{}.log", meta.id))) else {
            year.history.unread += 1;
            continue;
        };
        let records = event::retire(records);
        let asked = cli_journal::path_of(&paths.cli_sessions, meta).and_then(|path| cli_journal::asked(&path).ok());
        let told = match asked {
            Some(asked) => from_journal(meta, asked),
            None => from_log(meta, &records),
        };
        // The Agent CLI's journal counts a thread's replies one by one, as in Usage, and the log only its turns.
        let journal = replies.get(meta.agent_session.as_str()).filter(|_| !meta.agent_session.is_empty());
        let own = if journal.is_none() { ade_recs(meta, records, span.start, span.end) } else { Vec::new() };

        let thread = year.thread(&meta.id);
        for sent in told.sent.iter().filter(|sent| span.contains(&sent.at)) {
            let model = year.model(&sent.provider, &sent.model);
            last_model.insert(&meta.id, model);
            if seen_prompts.insert(sent.at) {
                let family = family_of(&sent.provider, &sent.model);
                year.history.prompts.push(WrappedPrompt { thread, at: sent.at, family, model, command: sent.command });
            }
        }
        for (from, to) in told.turns.into_iter().filter(|(_, to)| span.contains(to)) {
            last_end.insert(&meta.id, to);
            if to >= input.compared_from && seen_turns.insert(from) {
                year.history.turns.push((thread, from, to));
            }
        }
        let own = own.iter().filter(|rec| seen_replies.insert(rec.at));
        for rec in journal.into_iter().flatten().copied().chain(own) {
            let model = year.model(&rec.provider, &rec.model);
            last_model.entry(&meta.id).or_insert(model);
            if let Some(usd) = dollars(rec).filter(|usd| *usd > 0.0) {
                *spend.entry((thread, model, rec.at / QUARTER_HOUR_MS * QUARTER_HOUR_MS)).or_default() += usd;
            }
        }
        if let Some(at) = settled_at(meta).filter(|at| span.contains(at)) {
            year.history.settled.push((thread, at));
        }
    }
    for meta in metas.iter().filter(|meta| is_task(meta)) {
        let Some(at) = last_end.get(meta.id.as_str()).copied() else { continue };
        let model = |id: &str| last_model.get(id).copied().flatten();
        let task = WrappedTask { thread: year.thread(&meta.parent), at, from: model(&meta.parent), to: model(&meta.id) };
        year.history.tasks.push(task);
    }
    year.history.prompts.sort_by_key(|prompt| prompt.at);
    year.history.spend = spend.into_iter().map(|((thread, model, at), usd)| WrappedSpend { thread, model, at, usd }).collect();
    year.history
}

fn check_input(input: &WrappedInput) -> Result<(), String> {
    check(&[input.since, input.until])?;
    if !(input.since..=input.until).contains(&input.compared_from) {
        return Err("The compared days lie outside the year asked for. Nothing was read.".into());
    }
    Ok(())
}

/// When things happened in this computer's threads between `input.since` and `input.until`.
#[tauri::command]
pub async fn wrapped_history(store: State<'_, Mutex<Store>>, input: WrappedInput) -> Result<WrappedHistory, String> {
    check_input(&input)?;
    let paths = super::paths(&store)?;
    crate::shell::task::spawn_blocking(move || history(&paths, &input)).await.map_err(|error| format!("Reading your year stopped early ({error}). Nothing was changed. Try again."))
}

#[cfg(test)]
mod tests {
    use super::*;
    use ade_core::event::{ConfigOption, Tokens};
    use serde_json::{Value, json};

    const YEAR: WrappedInput = WrappedInput { since: 1_000, until: 1_000_000, compared_from: 500_000, aliases: None, prices: None };

    struct Home(tempfile::TempDir);

    impl Home {
        fn new() -> Self {
            let home = Self(tempfile::tempdir().unwrap());
            for dir in ["cli", "app/sessions"] {
                std::fs::create_dir_all(home.0.path().join(dir)).unwrap();
            }
            home
        }

        fn log(&self, id: &str, events: Vec<(u64, Event)>) {
            let records: Vec<_> = (0..).zip(events).map(|(seq, (at, event))| Record { seq, at, event }).collect();
            Store::open(&self.0.path().join("app")).unwrap().open_session(id).unwrap().0.append(&records).unwrap();
        }

        fn journal(&self, id: &str, lines: &[Value]) {
            std::fs::write(self.0.path().join(format!("cli/{id}.jsonl")), lines.iter().map(|line| format!("{line}\n")).collect::<String>()).unwrap();
        }

        fn year(&self, metas: Vec<SessionMeta>) -> WrappedHistory {
            self.year_of(metas, &YEAR)
        }

        fn year_of(&self, metas: Vec<SessionMeta>, input: &WrappedInput) -> WrappedHistory {
            let at = |name: &str| self.0.path().join(name);
            let access = super::super::access::read(&at("app"));
            let kept = Default::default();
            let paths = Paths {
                cli_sessions: at("cli"),
                catalog: at("models.json"),
                root: at("app"),
                metas,
                claude: at("claude"),
                codex: at("codex"),
                copilot: at("copilot"),
                access,
                kept,
                chatgpt: Default::default(),
            };
            history(&paths, input)
        }
    }

    fn thread(id: &str, command: &[&str]) -> SessionMeta {
        SessionMeta { id: id.into(), command: command.iter().map(|part| part.to_string()).collect(), updated: 900_000, ..SessionMeta::default() }
    }

    fn says(text: &str) -> Event {
        Event::User { text: text.into(), attachments: Vec::new() }
    }

    fn runs(model: &str) -> Event {
        Event::Config { options: vec![ConfigOption { id: "model".into(), current: model.into(), ..ConfigOption::default() }] }
    }

    fn ends() -> Event {
        Event::TurnEnd { stop_reason: "end_turn".into(), tokens: Some(Tokens { input: 1, output: 1, cached: 0, total: 2 }) }
    }

    fn costs(total: f64) -> Event {
        Event::Usage { used: 0, size: 0, cost: Some(total) }
    }

    fn sent(year: &WrappedHistory) -> Vec<(&str, u64, bool)> {
        year.prompts.iter().map(|prompt| (year.threads[prompt.thread as usize].as_str(), prompt.at, prompt.command)).collect()
    }

    #[test]
    fn only_what_the_user_sent_in_the_year_counts_and_no_text_leaves() {
        let home = Home::new();
        home.log(
            "s1",
            vec![
                (500, says("last year")),
                (2_000, runs("gpt-6.3-astra")),
                (2_001, says("a secret plan")),
                (2_002, Event::TurnStart),
                (2_003, costs(1.5)),
                (2_500, ends()),
                (3_000, says("/model sol")),
                (4_000, says("Message from another agent session \"x\" in \"/src\", not from the user.")),
                (5_000, Event::Woke { kind: "schedule".into(), text: "nightly".into(), context: false }),
                (5_001, says("nightly")),
                (600_000, says("/Users/me/notes.md is wrong")),
                (600_001, Event::TurnStart),
                (600_009, ends()),
            ],
        );
        let hidden = SessionMeta { private: true, ..thread("s2", &["codex"]) };
        home.log("s2", vec![(2_000, says("private"))]);
        let year = home.year(vec![thread("s1", &["codex", "app-server"]), hidden]);

        assert_eq!(sent(&year), [("s1", 2_001, false), ("s1", 3_000, true), ("s1", 600_000, false)]);
        assert_eq!(year.turns, [(0, 600_001, 600_009)], "turns are listed from the compared days on");
        assert_eq!(year.models, [WrappedModel { name: "GPT-6.3 Astra".into(), family: WrappedFamily::Codex }]);
        assert_eq!(year.spend, [WrappedSpend { thread: 0, model: Some(0), at: 0, usd: 1.5 }]);
        let sent = serde_json::to_string(&year).unwrap();
        assert!(!sent.contains("secret") && !sent.contains("notes") && !sent.contains("/src"), "{sent}");
    }

    #[test]
    fn a_thread_the_cli_serves_is_read_from_its_journal_with_its_subagents() {
        let home = Home::new();
        let user = |text: &str| json!({"type": "message", "message": {"role": "user", "content": []}, "display": {"text": text}});
        let used = |id: &str, at: u64, usd: f64| json!({"type": "usage", "id": id, "provider": "anthropic", "model": "claude-opus-5-5", "timestamp": at, "billed": usd});
        home.journal("j1", &[json!({"type": "session", "timestamp": 1_500}), user("build"), used("a", 2_000, 2.0), user("and test"), used("b", 700_000, 1.0), used("c", 700_500, 1.0)]);
        home.journal("j2", &[json!({"type": "session", "timestamp": 1_600}), json!({"type": "parent", "session": "j1"}), used("d", 2_100, 0.5)]);
        let meta = SessionMeta { agent_session: "j1".into(), ..thread("s1", &["agent", "serve"]) };
        let year = home.year(vec![meta]);

        assert_eq!(sent(&year), [("s1", 2_000, false), ("s1", 700_000, false)]);
        assert_eq!(year.turns, [(0, 700_000, 700_500)]);
        assert_eq!(year.models, [WrappedModel { name: "Opus 5.5".into(), family: WrappedFamily::Claude }]);
        assert_eq!(year.spend.iter().map(|spend| spend.usd).sum::<f64>(), 4.5);
    }

    #[test]
    fn a_thread_another_one_started_is_its_task_and_a_fork_repeats_nothing() {
        let home = Home::new();
        home.log("parent", vec![(2_000, runs("claude-opus-5-5")), (2_001, says("split it")), (2_002, Event::TurnStart), (2_009, ends())]);
        home.log("child", vec![(3_000, runs("gpt-6-sol")), (3_001, says("do a part")), (3_002, Event::TurnStart), (3_009, ends()), (4_000, says("thanks"))]);
        home.log("fork", vec![(2_001, says("split it")), (5_000, says("another way"))]);
        let child = SessionMeta { parent: "parent".into(), ..thread("child", &["codex"]) };
        let fork = SessionMeta { forked_from: "parent".into(), ..thread("fork", &["claude"]) };
        let settled = SessionMeta { section: Section::Settled, extra: [("sidebar".to_string(), json!({"settledAt": "1970-01-01T00:00:08Z"}))].into_iter().collect(), ..thread("parent", &["claude"]) };
        let year = home.year(vec![fork, child, settled]);

        assert_eq!(sent(&year), [("parent", 2_001, false), ("child", 4_000, false), ("fork", 5_000, false)]);
        let named = |model: Option<u32>| model.map(|at| year.models[at as usize].name.as_str());
        let tasks: Vec<_> = year.tasks.iter().map(|task| (year.threads[task.thread as usize].as_str(), task.at, named(task.from), named(task.to))).collect();
        assert_eq!(tasks, [("parent", 3_009, Some("Opus 5.5"), Some("GPT-6 Sol"))]);
        assert_eq!(year.settled.iter().map(|(thread, at)| (year.threads[*thread as usize].as_str(), *at)).collect::<Vec<_>>(), [("parent", 8_000)]);
    }

    #[test]
    fn a_model_is_named_only_when_it_is_public() {
        let catalog = [Entry { provider: "openrouter".into(), id: "x-ai/grok-5-fast".into(), price: None }, Entry { provider: "anthropic".into(), id: "claude-opus-9".into(), price: None }];
        let name = |id: &str| public_name(&catalog, id);
        assert_eq!(name("anthropic/claude-haiku-4.5").as_deref(), Some("Haiku 4.5"));
        assert_eq!(name("claude-haiku-4-5-20251001").as_deref(), Some("Haiku 4.5"));
        assert_eq!(name("opus[1m]").as_deref(), Some("Opus"));
        assert_eq!(name("usagefleet/codex/gpt-6.2-astra").as_deref(), Some("GPT-6.2 Astra"));
        assert_eq!(name("antigravity/gemini-3.8-flash-high").as_deref(), Some("Gemini 3.8 Flash"));
        assert_eq!(name("grok-5-fast").as_deref(), Some("Grok 5 Fast"));
        assert_eq!(name("claude-opus-9"), None);
        assert_eq!(name(""), None);
        assert_eq!(family_of("codex", ""), WrappedFamily::Codex);
        assert_eq!(family_of("usagefleet", "usagefleet/claude/claude-opus-9"), WrappedFamily::Claude);
        assert_eq!(family_of("opencode", "kimi-k3"), WrappedFamily::Opencode);
    }

    #[test]
    fn a_price_typed_in_usage_counts_here_too() {
        let home = Home::new();
        home.journal(
            "j1",
            &[
                json!({"type": "session", "timestamp": 1_500}),
                json!({"type": "usage", "id": "a", "provider": "own", "model": "mine", "timestamp": 2_000, "input": 1_000_000, "output": 500_000, "cache_read": 0, "cache_write": 0}),
            ],
        );
        let meta = SessionMeta { agent_session: "j1".into(), ..thread("s1", &["agent", "serve"]) };
        assert!(home.year(vec![meta.clone()]).spend.is_empty());

        let rates = CustomPrice { input: 2.0, output: 4.0, cache_read: 0.0, cache_write: 0.0 };
        let input = WrappedInput { aliases: Some([("mine".to_string(), "final".to_string())].into()), prices: Some([("final".to_string(), rates)].into()), ..YEAR };
        assert_eq!(home.year_of(vec![meta], &input).spend.iter().map(|spend| spend.usd).sum::<f64>(), 4.0);
    }

    #[test]
    fn a_window_that_is_not_a_year_is_refused() {
        assert!(check_input(&YEAR).is_ok());
        assert!(check_input(&WrappedInput { until: 1_000, ..YEAR }).is_err());
        assert!(check_input(&WrappedInput { compared_from: 2_000_000, ..YEAR }).is_err());
        assert!(check_input(&WrappedInput { until: u64::MAX, ..YEAR }).is_err());
    }
}
