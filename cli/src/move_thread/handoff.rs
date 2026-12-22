//! A move has one idempotency key and a fresh destination session id. The
//! receiver checks both before accepting bytes. The source keeps its entire
//! journal and can resolve a lost final reply without resending the workspace.
use std::fs;
use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};

use serde_json::{Value, json};

use super::{Incoming, MAX_BYTES, checkout, reject_secret, scratch};
use crate::agent::Agent;
use crate::settings::Settings;

const BAD: &str = "The handoff is incomplete or incompatible. Update Agent on both computers and try again.";
const LARGE: &str = "The transfer exceeds 50 MiB. Push the branch or remove large new files before moving.";
const READ_ONLY: &str = "This thread has moved and is read-only. Open it on the destination computer.";
const RECEIPT: &str = "This session is already here and belongs to another operation. The existing session was kept.";
const MAX_HISTORY: usize = 5 * 1024 * 1024;
const MODES: [&str; 5] = ["plan", "ask", "accept-edits", "auto", "full-access"];

fn field<'a>(message: &'a Value, key: &str) -> Result<&'a str, String> {
    message[key].as_str().filter(|s| !s.is_empty() && !s.contains(char::is_control)).ok_or_else(|| BAD.into())
}

fn identity(request: &Value) -> Result<(&str, &str), String> {
    let id = field(request, "session")?;
    let ticket = field(request, "ticket")?;
    if id.len() != 8 || ticket.len() != 32 || !id.bytes().chain(ticket.bytes()).all(|b| b.is_ascii_hexdigit()) {
        return Err(BAD.into());
    }
    Ok((id, ticket))
}

/// Keep receipts local. They are never appended to conversation JSONL, sent
/// to the model, copied by /export, or returned in the session list.
pub(crate) fn state(session: &Path) -> Result<Value, String> {
    let file = session.with_extension("move");
    let bytes = match fs::read(file) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(json!({})),
        Err(e) => return Err(format!("Cannot read this session's transfer status: {e}")),
    };
    let valid = |state: &Value| {
        state.is_object()
            && (state["maxMode"].is_null() || state["maxMode"].as_str().is_some_and(|mode| MODES.contains(&mode)))
            && (state["moved"].is_null() || state["moved"].is_object())
            && (state["pending"].is_null() || state["pending"].is_object())
    };
    serde_json::from_slice::<Value>(&bytes).ok().filter(valid).ok_or_else(|| "This session's transfer state is unreadable. Check the original session before continuing.".into())
}

fn save(session: &Path, value: &Value) -> Result<(), String> {
    write_state(session, value, false)
}

fn write_state(session: &Path, value: &Value, new: bool) -> Result<(), String> {
    let temp = session.with_extension(format!("move-{}", crate::api::oauth::random_hex(8)));
    let result = (|| {
        let mut file = crate::process::private_file().write(true).create_new(true).open(&temp)?;
        file.write_all(value.to_string().as_bytes())?;
        file.sync_all()?;
        drop(file);
        if new {
            // A receipt racing an upload is someone else's. Publication must
            // not clobber it, just as the journal itself uses a hard link.
            fs::hard_link(&temp, session.with_extension("move"))
        } else {
            crate::process::replace_with(&session.with_extension("move"), &temp)
        }
    })();
    if new || result.is_err() {
        let _ = fs::remove_file(temp);
    }
    result.map_err(|e| format!("Cannot save the transfer receipt: {e}"))
}

pub(crate) fn metadata(state: &Value, message: &mut Value) {
    if state["moved"].is_object() {
        message["moved"] = state["moved"].clone();
    }
    if state["pending"]["host"].is_string() {
        message["movePending"] = state["pending"]["host"].clone();
    }
    if state["maxMode"].is_string() {
        message["maxMode"] = state["maxMode"].clone();
    }
}

fn safe_path(text: &str) -> Result<PathBuf, String> {
    let path = PathBuf::from(text);
    if !path.is_absolute() || path.components().any(|c| matches!(c, Component::ParentDir)) || text.contains(char::is_control) || crate::tui::transfer_secret(text) {
        return Err("Select an absolute project path without credentials or parent components.".into());
    }
    Ok(path)
}

/// Only existing real directories may be ancestors of a new workspace. The
/// platform's own /tmp alias is allowed because macOS maps it to /private/tmp.
fn check_parents(path: &Path, home: &Path) -> Result<(), String> {
    for ancestor in path.ancestors().take_while(|p| *p != home) {
        if cfg!(target_os = "macos") && ancestor == Path::new("/tmp") {
            continue;
        }
        match fs::symlink_metadata(ancestor) {
            Ok(meta) if meta.is_dir() => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            _ => return Err("Choose a destination without links or conflicting files.".into()),
        }
    }
    Ok(())
}

/// A separate offer precedes every upload. A legacy host will reject the
/// request before seeing any conversation or project data.
pub(crate) fn prepare(home: &Path, request: &Value) -> Result<Value, String> {
    let (id, _) = identity(request)?;
    let scratch = request["scratch"].as_bool().ok_or(BAD)?;
    let mode = request.get("maxMode").map(|_| field(request, "maxMode")).transpose()?;
    if mode.is_some_and(|m| !MODES.contains(&m)) {
        return Err(BAD.into());
    }
    let mut bases = Vec::new();
    let (project, cwd, add) = if scratch {
        let root = scratch::root(home);
        (root.clone(), root.join(id), false)
    } else {
        let project = match request.get("relativeProject") {
            Some(relative) => {
                let relative = Path::new(relative.as_str().ok_or(BAD)?);
                if relative.components().any(|c| !matches!(c, Component::Normal(_))) {
                    return Err(BAD.into());
                }
                safe_path(home.join(relative).to_str().ok_or(BAD)?)?
            }
            None => safe_path(field(request, "project")?)?,
        };
        let name = project.file_name().and_then(|name| name.to_str()).filter(|name| !name.starts_with('.') && !super::excluded(name)).ok_or(BAD)?;
        check_parents(&project, home)?;
        let add = !project.try_exists().map_err(|e| e.to_string())?;
        if add {
            if request["addProject"] != true {
                return Ok(json!({"missing":true}));
            }
            if !project.parent().is_some_and(|p| p.is_dir()) || project.starts_with(home.join(".agents")) {
                return Err("Choose a new project folder under an existing directory on the destination.".into());
            }
        } else {
            bases = checkout::bases(&project)?;
        }
        let cwd = home.join(".agents/app/worktrees").join(name).join(id);
        (project, cwd, add)
    };
    check_parents(&cwd, home)?;
    let session = home.join(format!(".agents/sessions/{id}.jsonl"));
    if cwd.exists() || session.exists() || session.with_extension("move").exists() {
        return Err(RECEIPT.into());
    }
    let mut target = json!({"session":id,"cwd":cwd,"project":project,"scratch":scratch});
    if let Some(mode) = mode {
        target["maxMode"] = json!(mode);
    }
    Ok(json!({"target":target,"bases":bases,"add":add}))
}

/// Keep only visible conversational text. Provider credentials and accounts,
/// tool inputs/results, hidden prompt context, raw images, snapshots, shell
/// and subagent sessions, previous permissions and project trust stay local.
fn journal(agent: &Agent, target: &Value, reports: &str) -> Result<Vec<u8>, String> {
    reject_secret(agent.model.as_bytes())?;
    let header = json!({"type":"session","id":target["session"],"cwd":target["cwd"],"model":agent.model,"timestamp":crate::process::now_ms()});
    let config = json!({"type":"config","mode":"ask","model":agent.model,"effort":agent.effort,"window_target":true});
    let mut bytes = format!("{header}\n{config}\n").into_bytes();
    if !agent.title.is_empty() {
        reject_secret(agent.title.as_bytes())?;
        writeln!(bytes, "{}", json!({"type":"session_info","name":agent.title})).unwrap();
    }
    visible_history(bytes, &agent.history.display_messages(), reports, true)
}

/// Older receivers also accept ordinary session records. Never copy a raw
/// journal with provider identity, prompts hidden from the user or tool data.
pub(super) fn legacy_journal(session: &Path) -> Result<Vec<u8>, String> {
    let text = fs::read_to_string(session).map_err(|e| format!("Cannot read this session: {e}"))?;
    let mut header: Value = serde_json::from_str(text.lines().next().ok_or(BAD)?).map_err(|_| BAD)?;
    if header["type"] != "session" {
        return Err(BAD.into());
    }
    header.as_object_mut().ok_or(BAD)?.retain(|key, _| matches!(key.as_str(), "type" | "id" | "cwd" | "model" | "timestamp"));
    let saved = crate::agent::Session::decode_history(session, &text)?;
    let mut bytes = format!("{header}\n").into_bytes();
    if let Some(config) = saved.config {
        writeln!(bytes, "{}", json!({"type":"config","mode":"ask","model":config.model,"effort":config.effort})).unwrap();
    }
    if let Some(name) = text.lines().rev().filter_map(|line| serde_json::from_str::<Value>(line).ok()).find(|row| row["type"] == "session_info").and_then(|row| row["name"].as_str().map(String::from))
    {
        reject_secret(name.as_bytes())?;
        writeln!(bytes, "{}", json!({"type":"session_info","name":name})).unwrap();
    }
    reject_secret(&bytes)?;
    visible_history(bytes, &saved.history.display_messages(), "", false)
}

fn visible_history(mut bytes: Vec<u8>, messages: &[Value], reports: &str, require_user: bool) -> Result<Vec<u8>, String> {
    let mut rows = Vec::new();
    let mut used = bytes.len() + reports.len();
    for msg in messages.iter().rev() {
        let Some((role, mut text)) = crate::tui::conversation_text(msg) else { continue };
        let attachments = msg["attachments"].as_array().into_iter().flatten().filter_map(|v| v.as_str().and_then(crate::agent::PromptDisplay::filename)).collect::<Vec<_>>();
        if text.is_empty() && attachments.is_empty() {
            continue;
        }
        reject_secret(text.as_bytes())?;
        let mut row = json!({"type":"message"});
        if !attachments.is_empty() {
            let names = attachments.join(", ");
            reject_secret(names.as_bytes())?;
            row["display"] = json!({"text":text,"attachments":attachments});
            text.push_str(&format!("\n[Attachments on the original computer: {names}]"));
        }
        row["message"] = json!({"role":role,"content":[{"type":"text","text":text}]});
        let line = format!("{row}\n");
        if used + line.len() > MAX_HISTORY {
            break;
        }
        used += line.len();
        rows.push((role == "user", line));
    }
    // A provider cannot continue an orphaned assistant reply after truncation.
    while rows.last().is_some_and(|(user, _)| !user) {
        rows.pop();
    }
    if rows.is_empty() && (require_user || !messages.is_empty()) {
        return Err("Send a message before moving this conversation, or shorten its latest turn.".into());
    }
    for (_, line) in rows.into_iter().rev() {
        bytes.extend(line.as_bytes());
    }
    if !reports.is_empty() {
        let line = json!({"type":"message","message":{"role":"assistant","content":[{"type":"text","text":reports}]}});
        writeln!(bytes, "{line}").unwrap();
    }
    if bytes.len() > MAX_HISTORY {
        return Err(LARGE.into());
    }
    Ok(bytes)
}

/// Only accept the handoff's text projection. Importing arbitrary session
/// records here could restore a different permission mode or tool state.
fn validate_journal(bytes: &[u8], target: &Value) -> Result<(), String> {
    let text = std::str::from_utf8(bytes).map_err(|_| BAD)?;
    if !text.ends_with('\n') {
        return Err(BAD.into());
    }
    let only = |value: &Value, keys: &[&str]| value.as_object().is_some_and(|row| row.keys().all(|key| keys.contains(&key.as_str())));
    let mut prompt = false;
    for (index, line) in text.lines().enumerate() {
        let row: Value = serde_json::from_str(line).map_err(|_| BAD)?;
        match (index, row["type"].as_str()) {
            (0, Some("session")) if only(&row, &["type", "id", "cwd", "model", "timestamp"]) && row["id"] == target["session"] && row["cwd"] == target["cwd"] => {
                reject_secret(field(&row, "model")?.as_bytes())?;
                if row.get("timestamp").is_some_and(|time| !time.is_u64()) {
                    return Err(BAD.into());
                }
            }
            (0, _) => return Err(BAD.into()),
            (1, Some("config")) if only(&row, &["type", "model", "effort", "mode", "window_target"]) && row["mode"] == "ask" && row["window_target"] == true => {
                reject_secret(field(&row, "model")?.as_bytes())?;
                reject_secret(row["effort"].as_str().ok_or(BAD)?.as_bytes())?;
            }
            (_, Some("session_info")) if only(&row, &["type", "name"]) => reject_secret(row["name"].as_str().ok_or(BAD)?.as_bytes())?,
            (_, Some("message")) if only(&row, &["type", "message", "display"]) => {
                let message = &row["message"];
                if !only(message, &["role", "content"]) || !matches!(message["role"].as_str(), Some("user" | "assistant")) {
                    return Err(BAD.into());
                }
                let [block] = message["content"].as_array().ok_or(BAD)?.as_slice() else { return Err(BAD.into()) };
                if block["type"] != "text" || !only(block, &["type", "text"]) {
                    return Err(BAD.into());
                }
                let body = block["text"].as_str().ok_or(BAD)?;
                reject_secret(body.as_bytes())?;
                if let Some(display) = row.get("display") {
                    if !only(display, &["text", "attachments"]) {
                        return Err(BAD.into());
                    }
                    let names =
                        display["attachments"].as_array().ok_or(BAD)?.iter().map(|name| name.as_str().and_then(crate::agent::PromptDisplay::filename).ok_or(BAD)).collect::<Result<Vec<_>, _>>()?;
                    let shown = display["text"].as_str().ok_or(BAD)?;
                    if body != format!("{shown}\n[Attachments on the original computer: {}]", names.join(", ")) || display["attachments"] != json!(names) {
                        return Err(BAD.into());
                    }
                }
                prompt |= message["role"] == "user";
                if !prompt {
                    return Err(BAD.into());
                }
            }
            _ => return Err(BAD.into()),
        }
    }
    if !prompt {
        return Err(BAD.into());
    }
    Ok(())
}

fn reports(agent: &Agent, operation: &str, carried: &Value) -> Result<(String, Vec<checkout::Extra>), String> {
    let runs = agent.subagents.lock().unwrap();
    if runs.running() > 0 {
        return Err("Wait for subagents to finish or stop them before moving this thread.".into());
    }
    let mut reports = String::new();
    let mut extras = carried.as_array().into_iter().flatten().map(|name| name.as_str().map(|name| checkout::Extra::Existing(name.to_owned())).ok_or(BAD)).collect::<Result<Vec<_>, _>>()?;
    let mut paths = std::collections::HashSet::new();
    let cwd = crate::process::canonicalize(&agent.cwd).map_err(|e| e.to_string())?;
    for run in runs.list.iter().rev().take(500) {
        if run.launch.private || run.launch.script {
            continue;
        }
        let budget = 150_000usize.saturating_sub(reports.len());
        let task = run.task.chars().take(500).collect::<String>();
        let report = run.result_text().chars().take(8_000.min(budget)).collect::<String>();
        reports.push_str(&format!("\n{} · {task}\n{report}\n", run.id));
        if run.launch.on.is_some() {
            continue;
        }
        if let Ok(path) = crate::process::canonicalize(&run.launch.cwd)
            && path != cwd
            && paths.insert(path.clone())
        {
            let branch = format!("t3code/moved/{operation}/{}", extras.len() + 1);
            extras.push(checkout::Extra::Checkout { label: run.id.clone(), branch, dir: path });
        }
    }
    reject_secret(reports.as_bytes())?;
    Ok((reports, extras))
}

pub(crate) struct Move {
    pub host: String,
    pub cwd: PathBuf,
    pub settings: Box<Settings>,
    pub options: Value,
    pub limit: Option<String>,
    pub trust_for_run: Option<PathBuf>,
}

impl Move {
    pub(crate) fn run(self, agent: &Agent) -> Result<Value, String> {
        let path = agent.session.path.as_deref().ok_or("Private conversations cannot move between computers.")?;
        if self.cwd != agent.cwd {
            return Err("The workspace changed. Review the move again.".into());
        }
        let mut status = state(path)?;
        if status["moved"].is_object() {
            return Err(READ_ONLY.into());
        }
        let trusted = || {
            self.trust_for_run.as_deref() == Some(crate::prompt::trust_root(&agent.cwd).as_path())
                || self.settings.trusts(&agent.cwd) && crate::settings::load(&agent.home).is_ok_and(|settings| settings.trusts(&agent.cwd))
        };
        if self.host == "normal" {
            if self.limit.is_some() || !status["maxMode"].is_string() || !trusted() || status["pending"].is_object() {
                return Err("Only an unrestricted window in this trusted project can make the thread normal.".into());
            }
            status.as_object_mut().unwrap().remove("maxMode");
            save(path, &status)?;
            return Ok(json!({"text":"This is now a normal thread. Its current permission mode is unchanged.","normal":true}));
        }
        if status["maxMode"].is_string() {
            return Err("Make this a normal thread on its host before moving it again.".into());
        }
        let host = &self.host;
        if status["pending"].is_object() {
            if status["pending"]["host"] != *host {
                return Err("Check the pending transfer on its original destination first.".into());
            }
            return self.resolve(path, status);
        }
        crate::tailnet::check(&self.settings, host)?;
        let scratch = scratch::belongs(&agent.home, &agent.cwd);
        if scratch && (self.options.get("project").is_some() || self.options["addProject"] == true) {
            return Err("A No project thread continues in its own folder. Do not select a Git project.".into());
        }
        if self.options["scratch"] == true && !scratch {
            return Err("This is not a No project folder. Use a Git project to move it.".into());
        }
        let id = crate::api::oauth::random_hex(4);
        let ticket = crate::api::oauth::random_hex(16);
        let mut request = json!({"session":id,"ticket":ticket,"scratch":scratch});
        if let Some(limit) = &self.limit {
            request["maxMode"] = json!(limit);
        }
        let (mut reports, extras) = reports(agent, &id, &status["target"]["branches"])?;
        let source = if scratch {
            scratch::check(&agent.home, &agent.cwd)?;
            None
        } else {
            if !trusted() {
                return Err("Trust this project before moving its Git checkout. Review /trust on the source first.".into());
            }
            let (repo, branch, head) = checkout::source(&agent.cwd)?;
            if crate::tui::transfer_secret(&branch) {
                return Err(super::SECRET.into());
            }
            if self.options.get("project").is_some() {
                request["project"] = json!(safe_path(field(&self.options, "project")?)?);
            } else if let Ok(relative) = repo.strip_prefix(crate::process::canonicalize(&agent.home).unwrap_or_else(|_| agent.home.clone())) {
                request["relativeProject"] = json!(relative);
            } else {
                request["project"] = json!(repo);
            }
            request["addProject"] = json!(self.options["addProject"] == true);
            request["branch"] = json!(branch);
            request["tip"] = json!(head);
            Some(repo)
        };
        let offer = crate::tailnet::handoff(&self.settings, host, json!({"handoff":request}))?;
        if offer["missing"] == true {
            return Err(format!("Project missing on {host}. Choose Add project and move, or select an existing checkout."));
        }
        let target = &offer["target"];
        if target["session"] != id || target["scratch"] != scratch || target["maxMode"] != request["maxMode"] || offer["add"] == true && self.options["addProject"] != true {
            return Err(BAD.into());
        }
        safe_path(field(target, "cwd")?)?;
        safe_path(field(target, "project")?)?;
        let staging = agent.sessions_dir.join(format!(".sending-{ticket}"));
        crate::process::private_dir(&staging)?;
        let packed: Result<(Vec<u8>, Vec<u8>), String> = (|| {
            let bytes = if let Some(repo) = source {
                let bases: Vec<String> = serde_json::from_value(offer["bases"].clone()).map_err(|_| BAD)?;
                if bases.len() > 129 {
                    return Err(BAD.into());
                }
                let data = checkout::pack(&repo, &staging, &bases, &extras, &mut reports)?;
                let (_, branch, tip) = checkout::source(&repo)?;
                if request["branch"] != branch || request["tip"] != tip || !trusted() {
                    return Err("The project or its trust changed while preparing the move. Try again.".into());
                }
                data
            } else {
                if !extras.is_empty() {
                    reports.push_str("Separate subagent checkouts stayed on the source computer.\n");
                }
                scratch::pack(&agent.home, &agent.cwd, &staging)?
            };
            let journal = journal(agent, target, &reports)?;
            if journal.len() + bytes.len() > MAX_BYTES {
                return Err(LARGE.into());
            }
            Ok((journal, bytes))
        })();
        let _ = fs::remove_dir_all(staging);
        let (journal, data) = packed?;
        status["pending"] = json!({"host":host,"session":id,"ticket":ticket,"target":target});
        save(path, &status)?;
        let upload = json!({"request":request,"target":target,"add":offer["add"],"journal":journal.len(),"bytes":data.len()});
        match crate::tailnet::upload(&self.settings, host, upload, &journal, &data) {
            Ok(Some(receipt)) => self.finish(path, status, receipt),
            Ok(None) => self.resolve(path, status),
            Err(error) => {
                status.as_object_mut().unwrap().remove("pending");
                save(path, &status)?;
                Err(error)
            }
        }
    }

    fn resolve(&self, path: &Path, status: Value) -> Result<Value, String> {
        let pending = &status["pending"];
        let body = json!({"handoff_receipt":{"session":pending["session"],"ticket":pending["ticket"]}});
        let response = crate::tailnet::handoff(&self.settings, &self.host, body).map_err(|_| self.pending())?;
        self.finish(path, status, response)
    }

    fn pending(&self) -> String {
        format!("Transfer pending on {}. Reconnect and use /move {} to check the receipt before continuing. Nothing will be sent again.", self.host, self.host)
    }

    fn finish(&self, path: &Path, mut status: Value, receipt: Value) -> Result<Value, String> {
        let expected = status.as_object_mut().unwrap().remove("pending").ok_or(BAD)?;
        if receipt["received"] == false {
            save(path, &status)?;
            return Ok(json!({"text":"The transfer did not complete. You can continue here or start a new move."}));
        }
        let reply = &receipt["target"];
        if receipt["received"] != true || ["session", "cwd", "project", "scratch", "maxMode"].iter().any(|key| reply[*key] != expected["target"][*key]) {
            return Err(self.pending());
        }
        let mut target = json!({});
        for key in ["session", "cwd", "project", "scratch", "maxMode"] {
            if let Some(value) = reply.get(key) {
                target[key] = value.clone();
            }
        }
        if let Some(detached) = reply["detached"].as_bool() {
            target["detached"] = json!(detached);
        }
        if let Some(branches) = reply["branches"].as_array() {
            if branches.len() > 500 || branches.iter().any(|b| b.as_str().is_none_or(|name| !checkout::moved_branch(name))) {
                return Err(self.pending());
            }
            target["branches"] = json!(branches);
        }
        target["host"] = json!(self.host);
        status["moved"] = target.clone();
        save(path, &status).map_err(|_| self.pending())?;
        target["moved"] = json!(true);
        target["text"] = json!(format!("Moved the conversation to {}. This copy is now read-only.", self.host));
        Ok(target)
    }
}

/// Notes that an arrived session is about to be deleted. Its receipt outlives it: the computer that sent the thread may
/// have missed the answer, and must not take a deleted copy for one that never came.
pub(crate) fn keep_receipt(session: &Path) {
    if let Ok(mut status) = state(session)
        && status["ticket"].is_string()
        && status["device"].is_string()
    {
        status["deleted"] = json!(true);
        let _ = write_state(session, &status, false);
    }
}

/// A source may ask only about the exact transfer its device initiated.
pub(crate) fn receipt(home: &Path, device: &str, request: &Value) -> Result<Value, String> {
    let (id, ticket) = identity(request)?;
    let session = home.join(format!(".agents/sessions/{id}.jsonl"));
    // A receipt without its session or this mark is what a crash before publication leaves.
    if !session.exists() && state(&session)?["deleted"] != true {
        // A writer may have accepted the bytes but not yet made them visible.
        // Taking the same lock closes the race with a late final commit.
        let _reservation = Incoming::reserve(home, id)?;
        return Ok(json!({"received":false}));
    }
    let saved = state(&session)?;
    if saved["ticket"] != ticket || saved["device"] != device {
        return Err(RECEIPT.into());
    }
    Ok(json!({"received":true,"target":saved["target"]}))
}

pub(crate) struct Receive {
    incoming: Incoming,
    device: String,
    request: Value,
    offer: Value,
    journal: usize,
    data: usize,
}

impl Receive {
    pub(crate) fn begin(home: &Path, device: &str, upload: &Value) -> Result<Self, String> {
        let request = &upload["request"];
        let (id, _) = identity(request)?;
        let incoming = Incoming::reserve(home, id)?;
        let offer = prepare(home, request)?;
        if offer["target"] != upload["target"] || !offer["target"].is_object() || offer["add"] != upload["add"] {
            return Err("The destination changed during the transfer. Review it and try again.".into());
        }
        let size = |key: &str| upload[key].as_u64().and_then(|size| usize::try_from(size).ok()).ok_or(BAD);
        let (journal, data) = (size("journal")?, size("bytes")?);
        if journal == 0 || journal > MAX_HISTORY || data > MAX_BYTES - journal {
            return Err(LARGE.into());
        }
        Ok(Self { incoming, device: device.into(), request: request.clone(), offer, journal, data })
    }

    pub(crate) fn receive(self, mut reader: impl Read) -> Result<Value, String> {
        let mut journal = vec![0; self.journal];
        let mut bytes = vec![0; self.data];
        reader.read_exact(&mut journal).and_then(|()| reader.read_exact(&mut bytes)).map_err(|_| "The connection closed before the handoff finished.")?;
        let mut target = self.offer["target"].clone();
        let cwd = safe_path(field(&target, "cwd")?)?;
        let project = safe_path(field(&target, "project")?)?;
        validate_journal(&journal, &target)?;
        let path = self.incoming.staging.join(super::SESSION);
        fs::write(&path, &journal).map_err(|e| e.to_string())?;
        self.incoming.prepare(&path)?;
        let parent = cwd.parent().ok_or(BAD)?;
        fs::create_dir_all(parent).map_err(|e| format!("Cannot create the workspace folder: {e}"))?;
        let mut details = json!({"ticket":self.request["ticket"],"device":self.device});
        if target["maxMode"].is_string() {
            details["maxMode"] = target["maxMode"].clone();
        }
        let checkout = if target["scratch"] == true {
            fs::create_dir(&cwd).map_err(|_| "This No project folder is already in use.")?;
            scratch::unpack(&bytes, &cwd).inspect_err(|_| {
                let _ = fs::remove_dir_all(&cwd);
            })?;
            None
        } else {
            let branch = self.request["branch"].as_str().ok_or(BAD)?;
            let tip = field(&self.request, "tip")?;
            let checkout = checkout::install(checkout::Target { project: &project, cwd: &cwd, branch, tip, add: self.offer["add"] == true }, &self.incoming.staging, &bytes)?;
            target["detached"] = json!(checkout.detached);
            target["branches"] = json!(checkout.extra);
            Some(checkout)
        };
        details["target"] = target.clone();
        let written = write_state(&self.incoming.destination, &details, true).and_then(|()| {
            self.incoming.publish().inspect_err(|_| {
                let _ = fs::remove_file(self.incoming.destination.with_extension("move"));
            })
        });
        if let Err(error) = written {
            if checkout.is_none() {
                let _ = fs::remove_dir_all(&cwd);
            }
            return Err(error);
        }
        if let Some(tx) = checkout {
            tx.commit();
        }
        Ok(json!({"received":true,"target":target}))
    }
}
