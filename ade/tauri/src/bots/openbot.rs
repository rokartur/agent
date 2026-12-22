//! Agents of the OpenBot app as bots here. OpenBot's MCP server takes tasks for the agents the user shares with a key
//! (https://github.com/openbot-hub/openbot/blob/main/docs/openbot-mcp.md). `ade --openbot-agent <id>` speaks ACP on
//! one side and that server's tools on the other, so such an agent works wherever another one does: in a session, on a
//! captain's team, in a group or a routine. It works in its own folder, in OpenBot and under OpenBot's rules, and gets
//! none of the bots' tools here.
//!
//! The key is a reference to the keychain or 1Password, read by the process that sends it, and it goes only to this
//! computer or over https.

use std::collections::BTreeMap;
use std::io::{BufRead as _, Write as _};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use ade_core::log::redact;
use ade_core::store::{read_json, write_json};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::forge::{curl, secret};

/// The first word of such an agent's command line; `ade_core` starts this app for it.
pub const FLAG: &str = ade_core::agents::OPENBOT_FLAG;
const ADDRESS: &str = "http://127.0.0.1:28418/mcp";
/// The longest one wait of the server takes.
const WAIT: u64 = 25;
/// How long OpenBot may be away, for an update say, before the turn fails. The task itself goes on there.
const AWAY: Duration = Duration::from_secs(5 * 60);
/// Between two looks when the server answers at once.
const PAUSE: Duration = Duration::from_secs(2);

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, specta::Type)]
#[serde(default)]
pub struct Connection {
    pub address: String,
    /// `keychain:<service>` or `op://...`; empty while nothing is connected.
    pub secret: String,
}

impl Default for Connection {
    fn default() -> Connection {
        Connection { address: ADDRESS.into(), secret: String::new() }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, specta::Type)]
#[serde(default)]
pub struct Shared {
    pub id: String,
    pub name: String,
    pub title: String,
    pub description: String,
    pub busy: bool,
}

/// The connection and what it reaches now.
#[derive(Clone, Debug, PartialEq, Serialize, specta::Type)]
pub struct OpenBot {
    pub connection: Connection,
    pub agents: Vec<Shared>,
    /// Why no agent is listed.
    pub problem: String,
}

fn folder(root: &Path) -> PathBuf {
    root.join("bots")
}

fn load(root: &Path) -> Result<Connection, String> {
    Ok(read_json(&folder(root).join("openbot.json"))?.unwrap_or_default())
}

/// A key in clear text goes to this computer alone.
fn check(connection: &Connection) -> Result<(), String> {
    let address = connection.address.trim();
    let here = address.strip_prefix("http://").and_then(|rest| rest.split('/').next()).map(|host| host.rsplit_once(':').map_or(host, |(host, _)| host));
    if !address.starts_with("https://") && !here.is_some_and(|host| ["127.0.0.1", "localhost", "[::1]"].contains(&host)) {
        return Err("Give an https address, or http on this computer.".into());
    }
    if !connection.secret.is_empty() && !connection.secret.starts_with("keychain:") && !connection.secret.starts_with("op://") {
        return Err("Give the key as a keychain:<service> or op://vault/item/field reference. Agent keeps the reference and never the value.".into());
    }
    Ok(())
}

pub fn save(root: &Path, connection: Connection) -> Result<(), String> {
    let connection = Connection { address: connection.address.trim().into(), secret: connection.secret.trim().into() };
    check(&connection)?;
    std::fs::create_dir_all(folder(root)).map_err(|error| error.to_string())?;
    write_json(&folder(root).join("openbot.json"), &serde_json::to_value(connection).map_err(|error| error.to_string())?)
}

pub fn view(root: &Path) -> Result<OpenBot, String> {
    let connection = load(root)?;
    if connection.secret.is_empty() {
        return Ok(OpenBot { connection, agents: Vec::new(), problem: String::new() });
    }
    let listed = Client::open(&Real, &connection).and_then(|client| client.call("list_agents", json!({})));
    Ok(match listed {
        Ok(found) => OpenBot { connection, agents: serde_json::from_value(found["agents"].clone()).unwrap_or_default(), problem: String::new() },
        Err(trouble) => OpenBot { connection, agents: Vec::new(), problem: trouble.text() },
    })
}

fn quoted(text: &str) -> String {
    text.replace('\\', "\\\\").replace('"', "\\\"").replace('\n', "\\n").replace('\r', "\\r").replace('\t', "\\t")
}

#[derive(Clone, Debug, PartialEq)]
enum Trouble {
    /// The other side refused the key: asking again changes nothing.
    Access(String),
    Other(String),
}

impl Trouble {
    fn text(&self) -> String {
        match self {
            Trouble::Access(why) => format!("Access was refused: {}", redact(why)),
            Trouble::Other(why) => redact(why),
        }
    }
}

/// The way out of this process; the tests have another.
trait Wire {
    fn secret(&self, reference: &str) -> Result<String, Trouble>;
    /// Runs curl with `config` on its stdin.
    fn call(&self, config: &str) -> Result<String, Trouble>;
}

struct Real;

impl Wire for Real {
    fn secret(&self, reference: &str) -> Result<String, Trouble> {
        secret(reference).map_err(Trouble::Other)
    }

    fn call(&self, config: &str) -> Result<String, Trouble> {
        let output = curl(config).map_err(Trouble::Other)?;
        let said = String::from_utf8_lossy(&output.stdout).into_owned();
        if !output.status.success() {
            return Err(Trouble::Other(format!("It could not be reached: {}", String::from_utf8_lossy(&output.stderr).trim())));
        }
        let (body, code) = said.rsplit_once("\nADE_HTTP=").unwrap_or((&said, "0"));
        match code.trim().parse::<u16>().unwrap_or(0) {
            200..=399 => Ok(body.into()),
            status @ (401 | 403) => Err(Trouble::Access(format!("the server answered {status}."))),
            429 => Err(Trouble::Other("It asked to be left alone for a while.".into())),
            status => Err(Trouble::Other(format!("It answered {status}: {}", body.chars().take(200).collect::<String>()))),
        }
    }
}

/// OpenBot's MCP server over Streamable HTTP.
struct Client<'a> {
    wire: &'a dyn Wire,
    address: String,
    key: String,
    /// `Mcp-Session-Id`, from a server that keeps sessions.
    session: String,
}

impl Client<'_> {
    fn open<'a>(wire: &'a dyn Wire, connection: &Connection) -> Result<Client<'a>, Trouble> {
        check(connection).map_err(Trouble::Other)?;
        if connection.secret.is_empty() {
            return Err(Trouble::Other("OpenBot is not connected. Connect it in Settings → Labs → Bots.".into()));
        }
        let mut client = Client { wire, address: connection.address.clone(), key: wire.secret(&connection.secret)?, session: String::new() };
        let hello = json!({ "protocolVersion": "2025-11-25", "capabilities": {}, "clientInfo": { "name": "agent", "version": env!("CARGO_PKG_VERSION") } });
        let (head, _) = client.post(&json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": hello }))?;
        client.session =
            head.lines().filter_map(|line| line.split_once(':')).find(|(name, _)| name.trim().eq_ignore_ascii_case("mcp-session-id")).map(|(_, id)| id.trim().to_string()).unwrap_or_default();
        client.post(&json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }))?;
        Ok(client)
    }

    /// The headers and the message that came back; Null for a notification.
    fn post(&self, message: &Value) -> Result<(String, Value), Trouble> {
        let mut config = format!(
            "url = \"{}\"\nproto = \"=http,https\"\ninclude\nheader = \"Authorization: Bearer {}\"\nheader = \"Content-Type: application/json\"\nheader = \"Accept: application/json, text/event-stream\"\nheader = \"Expect:\"\nheader = \"MCP-Protocol-Version: 2025-11-25\"\n",
            quoted(&self.address),
            quoted(&self.key)
        );
        if !self.session.is_empty() {
            config.push_str(&format!("header = \"Mcp-Session-Id: {}\"\n", quoted(&self.session)));
        }
        config.push_str(&format!("write-out = \"\\nADE_HTTP=%{{http_code}}\"\ndata-raw = \"{}\"\n", quoted(&message.to_string())));
        let answer = self.wire.call(&config)?.replace("\r\n", "\n");
        let (head, body) = answer.split_once("\n\n").unwrap_or(("", &answer));
        // One JSON message, or a stream of events of which the last answers.
        let body = body.trim();
        let found = serde_json::from_str(body).ok().or_else(|| body.lines().rev().filter_map(|line| line.strip_prefix("data:")).find_map(|data| serde_json::from_str(data.trim()).ok()));
        match found {
            Some(found) => Ok((head.into(), found)),
            None if message["id"].is_null() => Ok((head.into(), Value::Null)),
            None => Err(Trouble::Other("OpenBot gave an answer that cannot be read.".into())),
        }
    }

    fn call(&self, tool: &str, input: Value) -> Result<Value, Trouble> {
        let (_, answer) = self.post(&json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": { "name": tool, "arguments": input } }))?;
        if let Some(error) = answer["error"]["message"].as_str() {
            return Err(Trouble::Other(format!("OpenBot refused {tool}: {error}")));
        }
        let result = &answer["result"];
        let said = result["content"][0]["text"].as_str().unwrap_or_default();
        if result["isError"] == true {
            return Err(match said {
                "access_denied" => Trouble::Access("OpenBot no longer takes this key, or it does not allow this.".into()),
                "not_found" => Trouble::Other("OpenBot does not share this agent or task with the key.".into()),
                "" => Trouble::Other(format!("OpenBot refused {tool}.")),
                said => Trouble::Other(format!("OpenBot refused {tool}: {said}")),
            });
        }
        Ok(if result["structuredContent"].is_object() { result["structuredContent"].clone() } else { serde_json::from_str(said).unwrap_or_default() })
    }
}

/// How one prompt ended.
#[derive(Debug, PartialEq)]
enum End {
    Answer(String),
    Cancelled,
    Failed(String),
}

/// One prompt: a new task, or a message in the one this conversation has. `told` gets the task as soon as it is known.
struct Turn<'a> {
    agent: &'a str,
    text: &'a str,
    task: Option<String>,
    request: &'a str,
    cancelled: &'a AtomicBool,
}

fn work(client: &Client, turn: &Turn, told: &mut dyn FnMut(&str), say: &mut dyn FnMut(&str), pause: Duration) -> End {
    // The same request id again gives the same task, so a lost answer is asked for again.
    let mut away: Option<Instant> = None;
    let mut ask = |tool: &str, input: Value| loop {
        match client.call(tool, input.clone()) {
            Err(Trouble::Other(why)) if why.starts_with("It could not be reached") => {
                if away.get_or_insert_with(Instant::now).elapsed() > AWAY || turn.cancelled.load(Ordering::Relaxed) {
                    return Err(format!("OpenBot does not answer. Start it, then send your message again. {why}"));
                }
                std::thread::sleep(pause);
            }
            Err(trouble) => return Err(trouble.text()),
            Ok(found) => {
                away = None;
                return Ok(found);
            }
        }
    };
    let begun = match &turn.task {
        Some(task) => ask("send_task_message", json!({ "taskRef": task, "text": turn.text, "requestId": turn.request })),
        None => ask("start_task", json!({ "agentId": turn.agent, "text": turn.text, "requestId": turn.request })),
    };
    let begun = match begun {
        Ok(begun) => begun,
        Err(why) => return End::Failed(why),
    };
    let task = begun["taskRef"].as_str().map(String::from).or_else(|| turn.task.clone()).unwrap_or_default();
    let Some(receipt) = begun["receipt"].as_str() else { return End::Failed("OpenBot took the task and gave no receipt. Look for it in OpenBot.".into()) };
    told(&task);
    let mut asked = false;
    let mut stopped = false;
    loop {
        if turn.cancelled.load(Ordering::Relaxed) && !stopped {
            stopped = true;
            if let Err(why) = ask("stop_task", json!({ "taskRef": task })) {
                return End::Failed(format!("The task may still run in OpenBot. {why}"));
            }
        }
        let seen = match ask("wait_for_task", json!({ "receipt": receipt, "seconds": if stopped { 1 } else { WAIT } })) {
            Ok(seen) => seen,
            Err(why) => return End::Failed(why),
        };
        match seen["state"].as_str().unwrap_or_default() {
            "completed" => return End::Answer(seen["answer"].as_str().unwrap_or("It is done, without an answer.").into()),
            "cancelled" => return End::Cancelled,
            "interrupted" if stopped => return End::Cancelled,
            state @ ("failed" | "interrupted") => return End::Failed(seen["answer"].as_str().map_or_else(|| format!("The task {state} in OpenBot. Open it there to see why."), String::from)),
            "waiting_for_person" => {
                if !asked {
                    asked = true;
                    say("This waits for you in OpenBot: open the task there and answer it. The work goes on after that.\n\n");
                }
                std::thread::sleep(pause);
            }
            // The server waited already; one that did not must not be asked in a tight loop.
            _ => {
                asked = false;
                std::thread::sleep(pause.min(Duration::from_millis(500)));
            }
        }
    }
}

/// The task each conversation goes on in.
fn tasks(root: &Path) -> PathBuf {
    folder(root).join("openbot-tasks.json")
}

fn task_of(root: &Path, session: &str) -> Option<String> {
    let known: BTreeMap<String, String> = read_json(&tasks(root)).ok()??;
    known.get(session).cloned()
}

fn keep_task(root: &Path, session: &str, task: &str) -> Result<(), String> {
    let path = tasks(root);
    let _guard = ade_core::store::edit_turn(&path)?;
    let mut known: BTreeMap<String, String> = read_json(&path)?.unwrap_or_default();
    if known.insert(session.into(), task.into()).as_deref() != Some(task) {
        write_json(&path, &serde_json::to_value(known).map_err(|error| error.to_string())?)?;
    }
    Ok(())
}

/// The words of a prompt. OpenBot's tasks take text here, so a picture is named and not lost in silence.
fn words(prompt: &Value) -> String {
    let parts = prompt.as_array().into_iter().flatten().map(|part| match part["type"].as_str() {
        Some("text") => part["text"].as_str().unwrap_or_default().to_string(),
        Some("resource") => part["resource"]["text"].as_str().unwrap_or("[An attachment that cannot be sent to OpenBot.]").to_string(),
        Some("resource_link") => format!("[{}]", part["uri"].as_str().unwrap_or_default()),
        _ => "[An attachment that cannot be sent to OpenBot.]".to_string(),
    });
    parts.collect::<Vec<_>>().join("\n")
}

/// Speaks ACP on stdin and stdout for the OpenBot agent `agent`, until stdin closes.
pub fn run(root: &Path, agent: &str) {
    let out = Arc::new(Mutex::new(std::io::stdout()));
    let running: Arc<Mutex<BTreeMap<String, Arc<AtomicBool>>>> = Arc::default();
    for line in std::io::stdin().lock().lines().map_while(Result::ok) {
        let Ok(message) = serde_json::from_str::<Value>(&line) else { continue };
        let (id, params) = (message["id"].clone(), message["params"].clone());
        let session = params["sessionId"].as_str().unwrap_or_default().to_string();
        let result = match message["method"].as_str().unwrap_or_default() {
            "initialize" => json!({
                "protocolVersion": 1,
                "agentCapabilities": { "loadSession": false, "sessionCapabilities": { "resume": {} } },
                "agentInfo": { "name": "openbot", "title": "OpenBot", "version": env!("CARGO_PKG_VERSION") },
            }),
            "session/new" => json!({ "sessionId": format!("ob-{}", crate::ipc::new_id()) }),
            "session/resume" => json!({}),
            "session/cancel" => {
                if let Some(cancelled) = running.lock().unwrap().get(&session) {
                    cancelled.store(true, Ordering::Relaxed);
                }
                continue;
            }
            "session/prompt" => {
                let cancelled = Arc::new(AtomicBool::new(false));
                running.lock().unwrap().insert(session.clone(), cancelled.clone());
                let (out, root, agent, text) = (out.clone(), root.to_path_buf(), agent.to_string(), words(&params["prompt"]));
                std::thread::spawn(move || {
                    let mut say = |text: &str| {
                        let update = json!({ "sessionUpdate": "agent_message_chunk", "content": { "type": "text", "text": text } });
                        write(&out, &json!({ "jsonrpc": "2.0", "method": "session/update", "params": { "sessionId": session, "update": update } }));
                    };
                    let mut told = |task: &str| {
                        if let Err(error) = keep_task(&root, &session, task) {
                            eprintln!("ade: openbot: {error}");
                        }
                    };
                    let turn = Turn { agent: &agent, text: &text, task: task_of(&root, &session), request: &crate::ipc::new_id(), cancelled: &cancelled };
                    let end = match load(&root).map_err(Trouble::Other).and_then(|connection| Client::open(&Real, &connection)) {
                        Ok(client) => work(&client, &turn, &mut told, &mut say, PAUSE),
                        Err(trouble) => End::Failed(trouble.text()),
                    };
                    let answer = match end {
                        End::Answer(text) => {
                            say(&text);
                            json!({ "result": { "stopReason": "end_turn" } })
                        }
                        End::Cancelled => json!({ "result": { "stopReason": "cancelled" } }),
                        End::Failed(why) => json!({ "error": { "code": -32000, "message": why } }),
                    };
                    let mut reply = json!({ "jsonrpc": "2.0", "id": id });
                    reply.as_object_mut().expect("an object").extend(answer.as_object().expect("an object").clone());
                    write(&out, &reply);
                });
                continue;
            }
            _ if id.is_null() => continue,
            other => {
                write(&out, &json!({ "jsonrpc": "2.0", "id": id, "error": { "code": -32601, "message": format!("Method not found: {other}") } }));
                continue;
            }
        };
        write(&out, &json!({ "jsonrpc": "2.0", "id": id, "result": result }));
    }
}

fn write(out: &Mutex<std::io::Stdout>, message: &Value) {
    let mut out = out.lock().unwrap();
    let _ = writeln!(out, "{message}").and_then(|()| out.flush());
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    /// Answers tool calls in order; each says which tool it expects and what its arguments hold.
    struct Server(RefCell<Vec<(&'static str, &'static str, Value)>>);

    impl Wire for Server {
        fn secret(&self, _: &str) -> Result<String, Trouble> {
            Ok("key".into())
        }
        fn call(&self, config: &str) -> Result<String, Trouble> {
            assert!(config.contains("Authorization: Bearer key"));
            if config.contains("\\\"initialize\\\"") {
                return Ok("HTTP/1.1 200 OK\r\nMcp-Session-Id: s-1\r\n\r\n{\"jsonrpc\":\"2.0\",\"id\":1,\"result\":{}}".into());
            }
            assert!(config.contains("Mcp-Session-Id: s-1"));
            if config.contains("notifications/initialized") {
                return Ok("HTTP/1.1 202 Accepted\r\n\r\n".into());
            }
            let (tool, holds, answer) = self.0.borrow_mut().remove(0);
            assert!(config.contains(tool) && config.contains(holds), "{tool} {holds} is not in {config}");
            if answer.is_null() {
                return Err(Trouble::Other("It could not be reached: refused".into()));
            }
            let result = if answer.is_string() { json!({ "isError": true, "content": [{ "type": "text", "text": answer }] }) } else { json!({ "structuredContent": answer }) };
            Ok(format!("HTTP/1.1 200 OK\r\n\r\nevent: message\ndata: {}\n\n", json!({ "jsonrpc": "2.0", "id": 2, "result": result })))
        }
    }

    fn connection() -> Connection {
        Connection { secret: "keychain:openbot".into(), ..Connection::default() }
    }

    fn go(steps: Vec<(&'static str, &'static str, Value)>, task: Option<&str>, stop: bool) -> (End, String, String) {
        let server = Server(RefCell::new(steps));
        let client = Client::open(&server, &connection()).unwrap();
        let (mut said, mut kept) = (String::new(), String::new());
        let cancelled = AtomicBool::new(stop);
        let turn = Turn { agent: "agent-1", text: "Look", task: task.map(String::from), request: "r1", cancelled: &cancelled };
        let end = work(&client, &turn, &mut |task| kept = task.into(), &mut |text| said.push_str(text), Duration::ZERO);
        assert!(server.0.borrow().is_empty(), "every step was taken");
        (end, said, kept)
    }

    #[test]
    fn a_prompt_becomes_a_task_and_waits_for_its_answer() {
        let begun = json!({ "taskRef": "t1", "receipt": "d1", "state": "queued" });
        let (end, said, kept) = go(
            vec![
                // The first answer is lost: the same request id does not start a second task.
                ("start_task", "r1", Value::Null),
                ("start_task", "agent-1", begun),
                ("wait_for_task", "d1", json!({ "receipt": "d1", "state": "running", "answer": null })),
                ("wait_for_task", "d1", json!({ "state": "waiting_for_person", "answer": null })),
                ("wait_for_task", "d1", json!({ "state": "waiting_for_person", "answer": null })),
                ("wait_for_task", "d1", json!({ "state": "completed", "answer": "Three bugs." })),
            ],
            None,
            false,
        );
        assert_eq!((end, kept.as_str()), (End::Answer("Three bugs.".into()), "t1"));
        assert_eq!(said.matches("waits for you in OpenBot").count(), 1, "said once");
    }

    #[test]
    fn a_later_prompt_goes_on_in_its_task_and_a_stop_reaches_openbot() {
        let begun = || json!({ "taskRef": "t1", "receipt": "d2", "state": "queued" });
        let (end, ..) = go(vec![("send_task_message", "t1", begun()), ("wait_for_task", "d2", json!({ "state": "failed", "answer": null }))], Some("t1"), false);
        assert!(matches!(end, End::Failed(why) if why.contains("Open it there")));
        let steps = vec![("send_task_message", "t1", begun()), ("stop_task", "t1", json!({ "accepted": true })), ("wait_for_task", "d2", json!({ "state": "cancelled" }))];
        assert_eq!(go(steps, Some("t1"), true).0, End::Cancelled);
        let (end, ..) = go(vec![("start_task", "agent-1", json!("access_denied"))], None, false);
        assert!(matches!(end, End::Failed(why) if why.contains("no longer takes this key")));
    }

    #[test]
    fn the_key_is_a_reference_and_goes_in_clear_only_to_this_computer() {
        let to = |address: &str, secret: &str| check(&Connection { address: address.into(), secret: secret.into() });
        assert!(to("http://127.0.0.1:28418/mcp", "keychain:x").is_ok() && to("http://localhost/mcp", "").is_ok() && to("https://mcp.example.org/mcp", "op://a/b/c").is_ok());
        assert!(to("http://mcp.example.org/mcp", "keychain:x").is_err());
        assert!(to("http://127.0.0.1.example.org/mcp", "keychain:x").is_err());
        assert!(to("https://mcp.example.org/mcp", "obk_123").unwrap_err().contains("reference"));
    }

    #[test]
    fn each_conversation_keeps_its_own_task() {
        let folder = tempfile::tempdir().unwrap();
        std::fs::create_dir(folder.path().join("bots")).unwrap();
        assert_eq!(task_of(folder.path(), "a"), None);
        keep_task(folder.path(), "a", "t1").unwrap();
        keep_task(folder.path(), "b", "t2").unwrap();
        assert_eq!((task_of(folder.path(), "a").as_deref(), task_of(folder.path(), "b").as_deref()), (Some("t1"), Some("t2")));
        assert_eq!(words(&json!([{ "type": "text", "text": "a" }, { "type": "image" }])), "a\n[An attachment that cannot be sent to OpenBot.]");
    }
}
