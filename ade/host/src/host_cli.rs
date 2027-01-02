//! `thread start|send|show|configure|settle|unsettle|list`, `project add|remove|rename` and, in `environment`,
//! `environment link|list|unlink|name` from this computer's own command line (EXT-04 in `plans/ade-t3-parity.md`), after
//! T3 Code's `apps/server/src/cli/thread.ts`, `project.ts` and `environment.ts`.
//!
//! The command asks the running app over the owner's local socket (`desktop::owner_tool`), which only this user can
//! reach, and it asks for the tools an outside app gets (`external_mcp::tools`): there is one set of rules for what a
//! message, a question or an agent may be. Client access can be off. A private session is not there for it, as its
//! output may go anywhere. What waits is here: the app is asked in short steps, so Ctrl-C ends the wait and never
//! the turn.
//!
//! Exit codes: 0 done, 1 failed, 2 the thread waits for an answer or an approval.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::{Value, json};

mod environment;

const HELP: &str = "\
thread start PROJECT MESSAGE|- [--title TITLE] [--provider AGENT] [--model MODEL] [--option ID=VALUE]... [--local | --worktree BASE] [--output-schema FILE] [--wait] [--json]
thread send THREAD MESSAGE|- [--output-schema FILE] [--wait] [--json]
thread show THREAD [--messages N] [--json]
thread configure THREAD [--provider AGENT] [--model MODEL] [--option ID=VALUE]... [--json]
thread settle THREAD [--json]
thread unsettle THREAD [--json]
thread list [--project PROJECT] [--json]
project add PATH [--title TITLE] [--json]
project remove PROJECT [--force] [--json]
project rename PROJECT TITLE [--json]

PROJECT is a project's id or a path inside its folder. MESSAGE - reads the message from stdin.
send answers the question a thread waits on; otherwise the message starts a turn, or waits for the one that runs.
--local works in the project's folder, whatever new threads do by default.
--output-schema names a file holding a JSON Schema. The agent must return data matching it: --wait prints that data, with --json as `output`, and fails when the turn ends without it.
--wait ends with the turn. Exit codes: 0 done, 1 failed, 2 the thread waits for an answer.";

const TITLE_CHARS: usize = 80;
const MESSAGES: u64 = 10;
const PAGE: u64 = 100;
const ITEM_CHARS: u64 = 20_000;
/// Messages in one read of `show`: whole ones of the longest kind still fit in one answer of the app.
const SHOW_PAGE: u64 = 20;
/// How long the app holds one step of a wait.
const STEP_MS: u64 = 2000;
/// Steps in a row the app may refuse, as it does while it waits on as many threads as it can.
const MAX_REFUSED: u32 = 60;

/// A refusal of the app, or of the command line itself.
#[derive(Clone, Debug, PartialEq)]
pub struct Failure {
    pub code: String,
    pub message: String,
}

impl Failure {
    pub fn new(code: &str, message: impl Into<String>) -> Failure {
        Failure { code: code.into(), message: message.into() }
    }
}

fn usage<T>(message: impl Into<String>) -> Result<T, Failure> {
    Err(Failure::new("usage", message))
}

/// The tools of the running app, by name.
pub(crate) trait Tools {
    fn call(&self, name: &str, arguments: Value) -> Result<Value, Failure>;
    /// Waits before a step the app refused is asked again.
    fn pause(&self) {
        std::thread::sleep(Duration::from_secs(1));
    }
}

struct App;

impl Tools for App {
    fn call(&self, name: &str, arguments: Value) -> Result<Value, Failure> {
        crate::desktop::owner_tool(name, arguments)
    }
}

/// What a command prints, and how it ends.
#[derive(Debug, Default, PartialEq)]
pub(crate) struct Said {
    pub out: String,
    pub err: String,
    pub code: i32,
}

impl Said {
    fn out(text: impl Into<String>) -> Said {
        Said { out: text.into(), ..Said::default() }
    }
}

/// The words and flags of a command.
#[derive(Debug, Default, PartialEq)]
struct Given {
    words: Vec<String>,
    values: Vec<(String, String)>,
    switches: Vec<String>,
}

impl Given {
    /// Reads `args` with the flags the command knows: `values` take one, `switches` take none. `--option` may repeat.
    fn read(args: &[String], values: &[&str], switches: &[&str]) -> Result<Given, Failure> {
        let mut given = Given::default();
        let mut rest = args.iter();
        while let Some(arg) = rest.next() {
            if arg == "--" {
                given.words.extend(rest.cloned());
                break;
            }
            let Some(flag) = arg.strip_prefix("--") else {
                given.words.push(arg.clone());
                continue;
            };
            let (name, joined) = flag.split_once('=').map_or((flag, None), |(name, value)| (name, Some(value.to_string())));
            if switches.contains(&name) && joined.is_none() {
                given.switches.push(name.into());
            } else if values.contains(&name) {
                let Some(value) = joined.or_else(|| rest.next().cloned()).filter(|value| !value.is_empty()) else { return usage(format!("--{name} needs a value.")) };
                if name != "option" && given.value(name).is_some() {
                    return usage(format!("--{name} is given more than once."));
                }
                given.values.push((name.into(), value));
            } else {
                return usage(format!("Unknown flag --{name}.\n{HELP}"));
            }
        }
        Ok(given)
    }

    fn value(&self, name: &str) -> Option<&str> {
        self.values.iter().find(|(known, _)| known == name).map(|(_, value)| value.as_str())
    }

    fn has(&self, name: &str) -> bool {
        self.switches.iter().any(|known| known == name)
    }

    fn words<const N: usize>(&self) -> Result<[&str; N], Failure> {
        let words: Vec<&str> = self.words.iter().map(String::as_str).collect();
        words.try_into().or_else(|words: Vec<&str>| usage(format!("This command takes {N} argument(s), not {}.\n{HELP}", words.len())))
    }

    /// `--option id=value`, each id once.
    fn options(&self) -> Result<Vec<Value>, Failure> {
        let mut options: Vec<(&str, &str)> = Vec::new();
        for (_, text) in self.values.iter().filter(|(name, _)| name == "option") {
            let Some((id, value)) = text.split_once('=').filter(|(id, value)| !id.is_empty() && !value.is_empty()) else { return usage(format!("--option '{text}' is not id=value.")) };
            if options.iter().any(|(known, _)| *known == id) {
                return usage(format!("--option {id} is given more than once."));
            }
            options.push((id, value));
        }
        Ok(options.into_iter().map(|(id, value)| json!({"id": id, "value": value})).collect())
    }

    /// The agent, model and options asked for, as the tools take them.
    fn setup(&self) -> Result<Value, Failure> {
        let mut setup = json!({});
        for (flag, key) in [("provider", "agent"), ("model", "model")] {
            if let Some(value) = self.value(flag) {
                setup[key] = json!(value);
            }
        }
        let options = self.options()?;
        if !options.is_empty() {
            setup["options"] = json!(options);
        }
        Ok(setup)
    }
}

/// The JSON Schema in the file `--output-schema` names. What in it is of no use, the app says.
fn schema_of(given: &Given, cwd: &Path) -> Result<Option<Value>, Failure> {
    let Some(path) = given.value("output-schema") else { return Ok(None) };
    let schema = std::fs::read_to_string(absolute(path, cwd)).ok().and_then(|text| serde_json::from_str::<Value>(&text).ok()).filter(Value::is_object);
    match schema {
        Some(schema) => Ok(Some(schema)),
        None => usage(format!("{path} does not hold a JSON Schema object.")),
    }
}

/// The message named by `argument`: itself, or all of stdin for `-`.
fn message_of(argument: &str, stdin: &mut dyn Read) -> Result<String, Failure> {
    let mut text = argument.to_string();
    if argument == "-" {
        text.clear();
        stdin.read_to_string(&mut text).map_err(|_| Failure::new("usage", "Cannot read the message from stdin as UTF-8."))?;
    }
    if text.trim().is_empty() { usage("The message is empty.") } else { Ok(text) }
}

fn words(value: &Value) -> &str {
    value.as_str().unwrap_or_default()
}

fn list(value: &Value) -> impl Iterator<Item = &Value> {
    value.as_array().into_iter().flatten()
}

/// Every item of a tool's pages, under `key`.
fn all(tools: &dyn Tools, name: &str, key: &str, arguments: &Value) -> Result<Vec<Value>, Failure> {
    let (mut items, mut cursor) = (Vec::new(), json!(0));
    while !cursor.is_null() {
        let mut asked = arguments.clone();
        (asked["cursor"], asked["limit"]) = (cursor, json!(PAGE));
        let page = tools.call(name, asked)?;
        items.extend(list(&page[key]).cloned());
        cursor = page["nextCursor"].clone();
    }
    Ok(items)
}

/// `path` as it is on the disk, or as it is spelled when it is not there.
fn real(path: &Path) -> PathBuf {
    ade_core::workspace::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

fn absolute(text: &str, cwd: &Path) -> PathBuf {
    match (text.strip_prefix('~'), std::env::home_dir()) {
        (Some(""), Some(home)) => home,
        (Some(rest), Some(home)) if rest.starts_with(['/', '\\']) => home.join(&rest[1..]),
        _ => cwd.join(text),
    }
}

/// The repository `path` is a worktree of, and where in it `path` is; none when it is in no other checkout.
fn main_checkout(path: &Path) -> Option<PathBuf> {
    let git = |flag: &str| {
        let output = std::process::Command::new("git")
            .env_remove("GIT_DIR")
            .env_remove("GIT_WORK_TREE")
            .arg("-C")
            .arg(path)
            .args(["rev-parse", "--path-format=absolute", flag])
            .output()
            .ok()
            .filter(|output| output.status.success())?;
        Some(PathBuf::from(String::from_utf8(output.stdout).ok()?.trim_end()))
    };
    let main = git("--git-common-dir")?.parent()?.to_path_buf();
    let inside = path.strip_prefix(real(&git("--show-toplevel")?)).ok()?.to_path_buf();
    Some(real(&main).join(inside))
}

/// The project named by its id, by its folder, or by a path inside it: the deepest one wins. A path inside a worktree
/// means the same path in the repository. `exactly` takes no path below the project's own folder.
fn project_of(tools: &dyn Tools, name: &str, cwd: &Path, exactly: bool) -> Result<Value, Failure> {
    let projects = all(tools, "agent_project_list", "projects", &json!({}))?;
    if let Some(project) = projects.iter().find(|project| project["projectId"] == name) {
        return Ok(project.clone());
    }
    let holds = |target: &Path| {
        projects
            .iter()
            .map(|project| (real(Path::new(words(&project["workspaceRoot"]))), project))
            .filter(|(root, _)| if exactly { root == target } else { target.starts_with(root) })
            .max_by_key(|(root, _)| root.components().count())
            .map(|(_, project)| project.clone())
    };
    let target = real(&absolute(name, cwd));
    holds(&target)
        .or_else(|| if exactly { None } else { main_checkout(&target).and_then(|target| holds(&target)) })
        .ok_or_else(|| Failure::new("not_found", format!("No project matches '{name}'. Pass a project's id or a path {}.", if exactly { "to its folder" } else { "inside its folder" })))
}

/// How a wait ended.
#[derive(Debug, PartialEq)]
struct Outcome {
    status: &'static str,
    error: String,
    /// The result the message asked for as data.
    output: Option<Value>,
}

/// Waits until `run`, or the turn that runs, ends or needs the person.
fn wait(tools: &dyn Tools, thread: &str, run: &Value) -> Result<Outcome, Failure> {
    let mut asked = json!({"threadId": thread, "timeoutMs": STEP_MS});
    if run.is_string() {
        asked["runId"] = run.clone();
    }
    let outcome = |status, error: &str| Ok(Outcome { status, error: error.into(), output: None });
    let mut refused = 0;
    loop {
        let step = match tools.call("agent_thread_wait", asked.clone()) {
            Ok(step) => step,
            // The app waits on as many threads as it does at once.
            Err(failure) if failure.code == "orchestration_error" && refused < MAX_REFUSED => {
                refused += 1;
                tools.pause();
                continue;
            }
            Err(failure) => return Err(failure),
        };
        refused = 0;
        match (words(&step["status"]), words(&step["stopReason"])) {
            ("needs_input", _) => return outcome("needs_input", ""),
            ("failed", _) => return outcome("failed", words(&step["message"])),
            ("queued", _) => return outcome("queued", "The turn before it did not end, so the message waits in the thread's queue. Send it on from there."),
            ("idle", "cancelled" | "canceled" | "interrupted") => return outcome("interrupted", ""),
            ("idle", "aborted" | "error" | "refusal") => return outcome("failed", ""),
            // The turn was asked for a result and ended without it.
            ("idle", _) if step["message"].is_string() => return outcome("failed", words(&step["message"])),
            ("idle", _) => return Ok(Outcome { status: "completed", error: String::new(), output: step.get("output").cloned() }),
            _ => {}
        }
    }
}

/// The whole text of an item, past the most one read gives.
fn full_text(tools: &dyn Tools, thread: &str, item: &Value) -> Result<String, Failure> {
    let (mut text, mut part) = (words(&item["text"]).to_string(), item.clone());
    while part["textTruncated"] == true && part["nextTextOffset"].is_u64() {
        let page = tools.call("agent_thread_read", json!({"threadId": thread, "itemId": item["itemId"], "textOffset": part["nextTextOffset"], "maxCharsPerItem": ITEM_CHARS}))?;
        part = page["items"][0].clone();
        text.push_str(words(&part["text"]));
    }
    Ok(text)
}

/// What the agent said last since the last message to it.
fn reply_of(tools: &dyn Tools, thread: &str) -> Result<Option<String>, Failure> {
    let page = tools.call("agent_thread_read", json!({"threadId": thread, "limit": 1, "maxCharsPerItem": ITEM_CHARS}))?;
    match page["items"].get(0).filter(|item| item["type"] == "assistant") {
        Some(item) => full_text(tools, thread, item).map(Some),
        None => Ok(None),
    }
}

/// Ends a command that waits: the result asked for or else the reply alone, or how it went as JSON, with the exit code that says so.
fn waited(tools: &dyn Tools, thread: &str, run: &Value, json: bool) -> Result<Said, Failure> {
    let Outcome { status, error, output } = wait(tools, thread, run)?;
    let reply = if status == "completed" { reply_of(tools, thread)? } else { None };
    let (code, err) = match status {
        "completed" => (0, String::new()),
        "needs_input" => (2, format!("Thread {thread} is waiting for an answer. Open it in Agent, or answer its question with thread send.")),
        _ if error.is_empty() => (1, format!("Thread {thread} stopped with status {status}.")),
        _ => (1, format!("Thread {thread} stopped with status {status}: {error}")),
    };
    let out = if json {
        let error = if error.is_empty() { Value::Null } else { json!(error) };
        let mut said = json!({"threadId": thread, "runId": run, "status": status, "reply": reply, "error": error});
        if let Some(output) = output {
            said["output"] = output;
        }
        said.to_string()
    } else {
        output.map_or_else(|| reply.unwrap_or_default(), |output| output.to_string())
    };
    Ok(Said { out, err, code })
}

/// The first line of a message as a thread's title.
fn title_from(message: &str) -> String {
    let line = message.lines().map(str::trim).find(|line| !line.is_empty()).unwrap_or_default();
    if line.chars().count() <= TITLE_CHARS { line.into() } else { format!("{}…", line.chars().take(TITLE_CHARS - 1).collect::<String>().trim_end()) }
}

fn start(tools: &dyn Tools, args: &[String], cwd: &Path, stdin: &mut dyn Read, notice: &mut dyn FnMut(&str)) -> Result<Said, Failure> {
    let given = Given::read(args, &["title", "provider", "model", "option", "worktree", "output-schema"], &["local", "wait", "json"])?;
    let [project, message] = given.words()?;
    if given.has("local") && given.value("worktree").is_some() {
        return usage("--local can't be combined with --worktree.");
    }
    let mut launch = given.setup()?;
    if let Some(schema) = schema_of(&given, cwd)? {
        launch["outputSchema"] = schema;
    }
    let message = message_of(message, stdin)?;
    let project = project_of(tools, project, cwd, false)?;
    launch["projectId"] = project["projectId"].clone();
    launch["title"] = json!(given.value("title").map_or_else(|| title_from(&message), str::to_string));
    launch["message"] = json!(message);
    if let Some(base) = given.value("worktree") {
        launch["workspaceStrategy"] = json!({"type": "create_worktree", "baseRef": base});
    }
    if given.has("local") {
        launch["workspaceStrategy"] = json!({"type": "root"});
    }
    let launched = tools.call("agent_thread_launch", launch)?;
    let thread = words(&launched["threadId"]).to_string();
    if !given.has("wait") {
        return Ok(Said::out(if given.has("json") { launched.to_string() } else { thread }));
    }
    notice(&format!("Thread {thread}"));
    waited(tools, &thread, &launched["runId"], given.has("json"))
}

/// The answer `text` is to a question of `schema`, by the question's own field. One field alone can be answered from
/// a line of text; `<id>_typed` is where a choice takes an answer of one's own.
fn answer_to(schema: &Value, text: &str) -> Result<Value, Failure> {
    let nowhere = "This question cannot be answered from the command line. Answer it in Agent.";
    let Some(properties) = schema["properties"].as_object() else { return usage(nowhere) };
    let typed = |id: &str| ["_typed", "__other", "_other"].iter().map(|suffix| format!("{id}{suffix}")).find(|companion| properties.contains_key(companion));
    let companions: Vec<String> = properties.keys().filter_map(|id| typed(id)).collect();
    let fields: Vec<(&String, &Value)> = properties.iter().filter(|(id, _)| !companions.contains(id)).collect();
    let (id, field) = match fields.as_slice() {
        [one] => *one,
        [] => return usage(nowhere),
        _ => return usage(format!("The thread asks {} questions at once. Answer them in Agent.", fields.len())),
    };
    let said = text.trim();
    let many = field["type"] == "array";
    let source = if many { &field["items"] } else { field };
    let choices: Vec<(&str, &str)> = [&source["oneOf"], &source["anyOf"]]
        .into_iter()
        .flat_map(list)
        .filter_map(|choice| choice["const"].as_str().map(|value| (value, choice["title"].as_str().unwrap_or(value))))
        .chain(list(&source["enum"]).filter_map(Value::as_str).map(|value| (value, value)))
        .collect();
    let kind = words(&field["type"]);
    if choices.is_empty() {
        return match kind {
            "" | "string" => Ok(json!({id: said})),
            "boolean" => match said.to_lowercase().as_str() {
                "yes" | "true" | "y" => Ok(json!({id: true})),
                "no" | "false" | "n" => Ok(json!({id: false})),
                _ => usage("The question takes yes or no."),
            },
            "integer" => said.parse::<i64>().map(|number| json!({id: number})).or_else(|_| usage("The question takes a whole number.")),
            "number" => said.parse::<f64>().ok().filter(|number| number.is_finite()).map(|number| json!({id: number})).ok_or_else(|| Failure::new("usage", "The question takes a number.")),
            _ => usage(nowhere),
        };
    }
    let same = |choice: &&(&str, &str)| choice.0 == said || choice.1.to_lowercase() == said.to_lowercase();
    match (choices.iter().find(same), typed(id)) {
        (Some((value, _)), _) if many => Ok(json!({id: [value]})),
        (Some((value, _)), _) => Ok(json!({id: value})),
        (None, Some(companion)) => Ok(json!({companion: said})),
        (None, None) => usage(format!("The question takes one of: {}.", choices.iter().map(|(_, title)| *title).collect::<Vec<_>>().join(", "))),
    }
}

fn send(tools: &dyn Tools, args: &[String], cwd: &Path, stdin: &mut dyn Read, notice: &mut dyn FnMut(&str)) -> Result<Said, Failure> {
    let given = Given::read(args, &["output-schema"], &["wait", "json"])?;
    let [thread, message] = given.words()?;
    let schema = schema_of(&given, cwd)?;
    let message = message_of(message, stdin)?;
    let open: Vec<Value> = list(&tools.call("agent_pending_request", json!({"threadId": thread, "action": "list"}))?["requestIds"]).cloned().collect();
    let (sent, told) = match open.as_slice() {
        [] => {
            let mut asked = json!({"threadId": thread, "message": message, "mode": "queue"});
            if let Some(schema) = schema {
                asked["outputSchema"] = schema;
            }
            let sent = tools.call("agent_thread_send", asked)?;
            let told = if sent["delivery"] == "queued" { "Queued." } else { "Sent." };
            (sent, told)
        }
        [_] if schema.is_some() => return usage("The thread waits for an answer to its question, and an answer takes no --output-schema. Answer it first."),
        [request] => {
            let question = tools.call("agent_pending_request", json!({"threadId": thread, "action": "read", "requestId": request}))?;
            let answers = answer_to(&question["schema"], &message)?;
            tools.call("agent_pending_request", json!({"threadId": thread, "action": "respond", "requestId": request, "answers": answers}))?;
            (json!({"threadId": thread, "requestId": request, "delivery": "answered"}), "Answered.")
        }
        several => return usage(format!("The thread waits on {} questions. Answer them in Agent.", several.len())),
    };
    match (given.has("wait"), given.has("json")) {
        (true, json) => {
            notice(told);
            waited(tools, thread, &sent["runId"], json)
        }
        (false, true) => Ok(Said::out(sent.to_string())),
        (false, false) => Ok(Said::out(told)),
    }
}

fn status_of(thread: &Value) -> &str {
    match words(&thread["status"]) {
        "needs_you" => "needs input",
        status => status,
    }
}

fn show(tools: &dyn Tools, args: &[String]) -> Result<Said, Failure> {
    let given = Given::read(args, &["messages"], &["json"])?;
    let [thread] = given.words()?;
    let count = match given.value("messages").map(str::parse::<u64>) {
        None => MESSAGES,
        Some(Ok(count)) => count,
        Some(Err(_)) => return usage("--messages takes a whole number."),
    };
    let (mut messages, mut before, mut about) = (Vec::new(), Value::Null, Value::Null);
    loop {
        let left = count - messages.len() as u64;
        let mut asked = json!({"threadId": thread, "limit": left.clamp(1, SHOW_PAGE), "maxCharsPerItem": ITEM_CHARS});
        if before.is_u64() {
            asked["beforePosition"] = before.clone();
        }
        let page = tools.call("agent_thread_read", asked)?;
        if about.is_null() {
            about = page["thread"].clone();
        }
        // Newest first; a request for none still says which thread it is.
        for item in list(&page["items"]).take(left as usize) {
            let mut item = item.clone();
            item["text"] = json!(full_text(tools, thread, &item)?);
            item["textTruncated"] = json!(false);
            messages.push(item);
        }
        before = page["earlierPosition"].clone();
        if !before.is_u64() || messages.len() as u64 >= count {
            break;
        }
    }
    messages.reverse();
    if given.has("json") {
        return Ok(Said::out(json!({"thread": about, "messages": messages}).to_string()));
    }
    let mut text = format!("{}\n{}  {}  {}", words(&about["title"]), status_of(&about), words(&about["agent"]), words(&about["projectId"]));
    for message in &messages {
        let who = match (words(&message["type"]), message["createdBy"] == "agent", message["senderThreadId"].as_str()) {
            ("user", true, Some(sender)) => format!("Thread {sender}"),
            ("user", true, None) => "Another agent".into(),
            ("user", ..) => "You".into(),
            _ => "Agent".into(),
        };
        text.push_str(&format!("\n\n{who}:\n{}", words(&message["text"]).trim_end()));
    }
    Ok(Said::out(text))
}

fn configure(tools: &dyn Tools, args: &[String]) -> Result<Said, Failure> {
    let given = Given::read(args, &["provider", "model", "option"], &["json"])?;
    let [thread] = given.words()?;
    let mut setup = given.setup()?;
    if setup.as_object().is_some_and(|fields| !fields.is_empty()) {
        setup["threadId"] = json!(thread);
        tools.call("agent_thread_configure", setup)?;
    }
    let read = tools.call("agent_thread_configure", json!({"threadId": thread}))?;
    let about = tools.call("agent_thread_read", json!({"threadId": thread, "limit": 1, "maxCharsPerItem": 1}))?["thread"].clone();
    let agent = words(&about["agent"]);
    let model = list(&read["options"]).find(|option| option["category"] == "model").map(|option| words(&option["current"]));
    let options: Vec<&Value> = list(&read["options"]).filter(|option| option["category"] != "model").collect();
    if given.has("json") {
        return Ok(Said::out(json!({"threadId": thread, "provider": agent, "model": model, "options": read["options"], "unavailable": read["unavailable"]}).to_string()));
    }
    let mut text = model.map_or_else(|| agent.to_string(), |model| format!("{agent}/{model}"));
    for option in options {
        text.push_str(&format!("  {}={}", words(&option["id"]), words(&option["current"])));
    }
    // Without options only the agent's name is known: say why.
    Ok(Said { out: text, err: words(&read["unavailable"]).into(), code: 0 })
}

/// Files a thread as settled, or back among the active ones.
fn settle(tools: &dyn Tools, args: &[String], settled: bool) -> Result<Said, Failure> {
    let given = Given::read(args, &[], &["json"])?;
    let [thread] = given.words()?;
    tools.call("agent_thread_organize", json!({"threadId": thread, "action": if settled { "settle" } else { "unsettle" }}))?;
    if given.has("json") {
        return Ok(Said::out(json!({"threadId": thread, "settled": settled}).to_string()));
    }
    Ok(Said::out(if settled { "Settled." } else { "Unsettled." }))
}

fn threads(tools: &dyn Tools, args: &[String], cwd: &Path) -> Result<Said, Failure> {
    let given = Given::read(args, &["project"], &["json"])?;
    let [] = given.words()?;
    let mut asked = json!({});
    if let Some(project) = given.value("project") {
        asked["projectId"] = project_of(tools, project, cwd, false)?["projectId"].clone();
    }
    let threads = all(tools, "agent_thread_list", "threads", &asked)?;
    if given.has("json") {
        return Ok(Said::out(json!(threads).to_string()));
    }
    Ok(Said::out(threads.iter().map(|thread| format!("{}  {}  {}", words(&thread["threadId"]), status_of(thread), words(&thread["title"]))).collect::<Vec<_>>().join("\n")))
}

fn project(tools: &dyn Tools, args: &[String], cwd: &Path) -> Result<Said, Failure> {
    let Some((command, args)) = args.split_first() else { return usage(HELP) };
    let (done, line, json) = match command.as_str() {
        "add" => {
            let given = Given::read(args, &["title"], &["json"])?;
            let [path] = given.words()?;
            let root = real(&absolute(path, cwd));
            let mut asked = json!({"workspaceRoot": root.to_string_lossy()});
            if let Some(title) = given.value("title") {
                asked["title"] = json!(title);
            }
            let added = tools.call("agent_project_create", asked)?;
            let id = words(&added["projectId"]).to_string();
            (added, id, given.has("json"))
        }
        "remove" => {
            let given = Given::read(args, &[], &["force", "json"])?;
            let [name] = given.words()?;
            let project = project_of(tools, name, cwd, true)?;
            let done = tools.call("agent_project_delete", json!({"projectId": project["projectId"], "force": given.has("force")}))?;
            (done, format!("Removed {}. Its folder and its threads stay.", words(&project["title"])), given.has("json"))
        }
        "rename" => {
            let given = Given::read(args, &[], &["json"])?;
            let [name, title] = given.words()?;
            let project = project_of(tools, name, cwd, true)?;
            let done = tools.call("agent_project_update", json!({"projectId": project["projectId"], "title": title}))?;
            (done, format!("Renamed {} to {}.", words(&project["title"]), title.trim()), given.has("json"))
        }
        _ => return usage(HELP),
    };
    Ok(Said::out(if json { done.to_string() } else { line }))
}

pub(crate) fn run(tools: &dyn Tools, args: &[String], cwd: &Path, stdin: &mut dyn Read, notice: &mut dyn FnMut(&str)) -> Result<Said, Failure> {
    let [area, rest @ ..] = args else { return usage(HELP) };
    if rest.is_empty() || rest.iter().take_while(|arg| *arg != "--").any(|arg| matches!(arg.as_str(), "--help" | "-h")) {
        return Ok(Said::out(HELP));
    }
    if area == "project" {
        return project(tools, rest, cwd);
    }
    let (command, args) = (rest[0].as_str(), &rest[1..]);
    match command {
        "start" => start(tools, args, cwd, stdin, notice),
        "send" => send(tools, args, cwd, stdin, notice),
        "show" => show(tools, args),
        "configure" => configure(tools, args),
        "settle" => settle(tools, args, true),
        "unsettle" => settle(tools, args, false),
        "list" => threads(tools, args, cwd),
        _ => usage(HELP),
    }
}

/// Runs `thread …`, `project …` or `environment …`; None for any other command.
pub fn cli(args: &[String]) -> Option<i32> {
    let area = args.get(1).filter(|area| matches!(area.as_str(), "thread" | "project" | "environment"))?;
    let cwd = std::env::current_dir().unwrap_or_default();
    let (stdin, notice) = (&mut std::io::stdin().lock(), &mut |line: &str| eprintln!("{line}"));
    let said = match area.as_str() {
        "environment" => environment::run(&crate::desktop::owner_environment, &args[2..], &crate::root(), &cwd, stdin, notice),
        _ => run(&App, &args[1..], &cwd, stdin, notice),
    };
    let said = said.unwrap_or_else(|failure| Said { err: failure.message, code: 1, ..Said::default() });
    if !said.out.is_empty() {
        println!("{}", said.out);
    }
    if !said.err.is_empty() {
        eprintln!("{}", said.err);
    }
    Some(said.code)
}

#[cfg(test)]
mod tests;
