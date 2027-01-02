//! MCP servers from `mcp.json` and an ACP client, their tools offered to the model as `mcp__<server>__<tool>`.

mod client;
mod config;
pub(crate) mod gateway;
mod import;
mod managed;
pub use import::Import;
mod oauth;
mod tool_cache;
mod vault;
pub(crate) use oauth::login_stdio;

use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

pub use client::CONNECT_TIMEOUT;
use client::{Client, Launch};
use config::Server;

#[derive(Clone)]
pub struct Mcp {
    home: PathBuf,
    cwd: PathBuf,
    state: Arc<Mutex<State>>,
    /// Aborts every handshake, once the agent ends.
    stopping: Arc<AtomicBool>,
}

/// An `agent acp` session passes its editor's MCP servers to its subagents here, as the JSON list of session/new.
/// `process::command` drops it from every other child, since headers and env values can hold secrets.
pub const CLIENT_SERVERS_ENV: &str = "AGENT_ACP_MCP_SERVERS";

#[derive(Default)]
struct State {
    servers: Vec<Entry>,
    /// The servers an ACP client passed with session/new; `sync` runs them next to `mcp.json`'s, over one of the same name.
    client: Vec<Server>,
    /// `client` as the client sent it, which subagents get in CLIENT_SERVERS_ENV.
    client_list: Value,
    /// Why `mcp.json` could not be read, shown in /mcp.
    error: Option<String>,
    next_run: u64,
    on_change: Option<Arc<dyn Fn() + Send + Sync>>,
}

impl State {
    /// The tool `name` and the index of the server that runs it: the first that offers it, since two servers can share a name.
    fn offered_tool(&self, name: &str) -> Option<(usize, &Tool)> {
        self.servers.iter().enumerate().find_map(|(index, entry)| Some((index, entry.offers().iter().find(|tool| tool.schema["name"] == name)?)))
    }

    /// Why the server that had the tool `name` no longer offers it.
    fn failure(&self, name: &str) -> Option<String> {
        self.servers.iter().find_map(|entry| match &entry.connection {
            Connection::Failed(error) if entry.tools.iter().any(|tool| tool.schema["name"] == name) => {
                Some(format!("MCP server {} is not running: {}", entry.server.name, without_secrets(error, &entry.server.launch)))
            }
            _ => None,
        })
    }
}

/// `error` for the model: a server that refuses its key may print the key, or whatever else its entry gave it.
fn without_secrets(error: &str, launch: &Launch) -> String {
    let mut given: Vec<(&str, String)> = Vec::new();
    let hidden = |value| (value, "[hidden]".to_string());
    match launch {
        Launch::Stdio { args, env, .. } => {
            given.extend(env.iter().map(|(name, value)| (value.trim(), format!("${name}"))));
            given.extend(env.iter().flat_map(|(_, value)| secret_parts(value)).map(hidden));
            given.extend(args.windows(2).filter(|pair| pair[0].starts_with('-') && !pair[0].contains('=') && secret_name(&pair[0])).map(|pair| hidden(&pair[1])));
            given.extend(args.iter().flat_map(|arg| secret_parts(arg)).map(hidden));
        }
        Launch::Http { url, headers } => {
            given.extend(headers.iter().flat_map(|(_, value)| [Some(value.trim()), value.split_whitespace().last()]).flatten().map(hidden));
            given.extend(secret_parts(url).into_iter().map(hidden));
        }
    }
    // A shorter value, such as `1` or `on`, is part of ordinary words.
    given.retain(|(value, _)| value.len() >= 4);
    given.sort_by_key(|(value, _)| std::cmp::Reverse(value.len()));
    given.iter().fold(error.to_string(), |error, (value, shown)| error.replace(value, shown))
}

fn secret_name(name: &str) -> bool {
    let name = name.to_uppercase();
    let named = ["KEY", "TOKEN", "SECRET", "PASS", "AUTH", "COOKIE", "CREDENTIAL"].iter().any(|word| name.contains(word)) || name.split(['-', '_']).any(|word| word == "PAT");
    named && !name.contains([' ', '/', '\n'])
}

/// The secrets inside an argument or an address: `--token=x`, `Authorization: Bearer x`, `https://user:x@host` or a bare key.
fn secret_parts(text: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    if let Some((name, value)) = text.split_once(':')
        && secret_name(name)
    {
        parts.extend([Some(value.trim()), value.split_whitespace().last()].into_iter().flatten());
    }
    let key_like = |part: &&str| {
        part.len() >= 20 && part.contains(|c: char| c.is_ascii_digit()) && part.contains(|c: char| c.is_ascii_alphabetic()) && part.chars().all(|c| c.is_ascii_alphanumeric() || "-_.+:".contains(c))
    };
    for word in text.split(|c: char| c.is_whitespace() || "\"';?&#".contains(c)) {
        parts.extend(word.split_once('=').filter(|(name, _)| secret_name(name)).map(|(_, value)| value));
        if let Some((_, address)) = word.split_once("://") {
            let user = address.split('/').next().and_then(|host| host.rsplit_once('@'));
            parts.extend(user.map(|(user, _)| user.split_once(':').map_or(user, |(_, password)| password)));
            parts.extend(address.split(['/', '=']).filter(key_like));
        } else {
            parts.extend(Some(word).filter(key_like));
        }
    }
    parts
}

struct Entry {
    server: Server,
    approved: bool,
    /// Which connection attempt owns `connection`; 0 when none, so late answers of a replaced one are dropped.
    run: u64,
    connection: Connection,
    /// From the last start, which for an idle server may be that of an earlier session.
    tools: Vec<Tool>,
}

impl Entry {
    /// A call to a server that is not ready yet waits for it.
    fn offers(&self) -> &[Tool] {
        match self.connection {
            Connection::Idle | Connection::Connecting | Connection::Ready(_) => &self.tools,
            Connection::Off | Connection::LoggingIn | Connection::Failed(_) => &[],
        }
    }
}

enum Connection {
    Off,
    /// Not running; the first call of one of its tools starts it.
    Idle,
    Connecting,
    LoggingIn,
    Ready(Arc<Client>),
    Failed(String),
}

struct Tool {
    /// The server's own name for it; `schema["name"]` holds the name the model sees.
    name: String,
    schema: Value,
    /// The server's `readOnlyHint`.
    read_only: bool,
}

impl Tool {
    fn only_reads(&self, server: &Server) -> bool {
        server.trusted_hints && self.read_only
    }
}

/// One row of /mcp.
pub struct View {
    pub name: String,
    /// The command line or the URL.
    pub target: String,
    pub status: Status,
    /// Whether the server is reached over HTTP, so it can take an OAuth login.
    pub http: bool,
    pub logged_in: bool,
    /// False when `mcp.json` sets `"enabled": false`.
    pub enabled: bool,
    /// The key to add to `settings.approved_mcp` before this project server may run.
    pub approval: Option<String>,
    /// The merged entry, launch fields first, before `${VAR}` expansion: what the user approves.
    pub entry: String,
    pub origins: Vec<String>,
}

pub enum Status {
    Off,
    Connecting,
    LoggingIn,
    Idle { tools: usize },
    Ready { tools: usize },
    Failed(String),
}

impl Mcp {
    /// No servers until the first `sync`.
    pub fn new(home: &Path, cwd: &Path) -> Mcp {
        Mcp { home: home.to_path_buf(), cwd: cwd.to_path_buf(), state: Arc::default(), stopping: Arc::default() }
    }

    pub fn configuration_paths(&self) -> [String; 3] {
        config::locations(&self.home, &self.cwd)
            .map(|(path, _, _)| path.strip_prefix(&self.home).map_or_else(|_| path.display().to_string(), |local| format!("~/{}", local.display().to_string().replace(std::path::MAIN_SEPARATOR, "/"))))
    }

    /// Called from a connection's thread whenever a server's status changes.
    pub fn on_change(&self, callback: impl Fn() + Send + Sync + 'static) {
        self.state.lock().unwrap().on_change = Some(Arc::new(callback));
    }

    /// Rereads `mcp.json`: starts enabled servers not in `disabled` whose project entry, if any, is in
    /// `approved`, stops the rest, and keeps connections whose command or URL did not change.
    pub fn sync(&self, disabled: &[String], approved: &[String]) {
        let (mut servers, error) = config::load(&self.home, &self.cwd);
        let mut state = self.state.lock().unwrap();
        state.error = error;
        servers.retain(|server| !state.client.iter().any(|client| client.name == server.name));
        servers.extend(state.client.iter().cloned());
        let mut previous = std::mem::take(&mut state.servers);
        for server in servers {
            let is_approved = server.approval.as_ref().is_none_or(|key| approved.contains(key));
            let wanted = server.enabled && is_approved && !disabled.contains(&server.name);
            let kept = previous.iter().position(|entry| entry.server.name == server.name && entry.server.launch == server.launch);
            let mut entry = match kept {
                Some(index) => previous.remove(index),
                None => Entry { server: server.clone(), approved: false, run: 0, connection: Connection::Off, tools: Vec::new() },
            };
            entry.server = server;
            entry.approved = is_approved;
            if !wanted {
                (entry.run, entry.connection, entry.tools) = (0, Connection::Off, Vec::new());
            }
            let stopped = match entry.connection {
                Connection::Off => true,
                Connection::Idle => !entry.server.starts_on_first_use(),
                _ => false,
            };
            state.servers.push(entry);
            if wanted && stopped {
                let index = state.servers.len() - 1;
                self.start(&mut state, index);
            }
        }
    }

    /// Replaces the servers an ACP client passed before with `list`, the `mcpServers` of its session/new, and syncs.
    pub fn set_client_servers(&self, list: &Value, disabled: &[String], approved: &[String]) -> Result<(), String> {
        let client = config::client_servers(list, &self.cwd)?;
        let mut state = self.state.lock().unwrap();
        state.client = client;
        state.client_list = list.clone();
        drop(state);
        self.sync(disabled, approved);
        Ok(())
    }

    /// The ACP client's servers in its own shape, as its session/new sent them; null when no client passed a list.
    pub fn client_list(&self) -> Value {
        self.state.lock().unwrap().client_list.clone()
    }

    /// Waits until no server of the client is still connecting or `limit` passes: a first prompt sent right after a
    /// window attached has the window's tools too. The user's own servers are not waited for.
    pub fn client_settled(&self, limit: Duration) {
        let start = Instant::now();
        let connecting = || {
            let state = self.state.lock().unwrap();
            state.servers.iter().any(|entry| matches!(entry.connection, Connection::Connecting) && state.client.iter().any(|client| client.name == entry.server.name))
        };
        while connecting() && start.elapsed() < limit {
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    /// Waits until no server is still connecting or `limit` passes. A server still connecting after it offers its tools
    /// once it connects.
    pub fn settled(&self, limit: Duration) {
        let start = Instant::now();
        let connecting = || self.state.lock().unwrap().servers.iter().any(|entry| matches!(entry.connection, Connection::Connecting));
        while connecting() && start.elapsed() < limit {
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    /// Ends the servers still connecting: only their connection's thread holds them, and one that ignores the end of its
    /// stdin would outlive the agent.
    pub fn stop_connecting(&self) {
        self.stopping.store(true, Ordering::Relaxed);
        self.settled(Duration::from_secs(2));
    }

    /// Drops the server's connection and starts a new one, unless the server is off. One that starts on first use
    /// only tells its tools again.
    pub fn reconnect(&self, name: &str) {
        let mut state = self.state.lock().unwrap();
        let Some(index) = state.servers.iter().position(|entry| entry.server.name == name) else { return };
        if !matches!(state.servers[index].connection, Connection::Off) {
            self.connect(&mut state, index, false);
        }
    }

    /// Opens the browser to log in to an enabled HTTP server, then reconnects with the new token.
    pub fn login(&self, name: &str) {
        let mut state = self.state.lock().unwrap();
        state.next_run += 1;
        let run = state.next_run;
        let Some(entry) = state.servers.iter_mut().find(|entry| entry.server.name == name) else { return };
        let Launch::Http { url, .. } = &entry.server.launch else { return };
        // The first login waits up to its timeout for the browser; a second one would open another tab.
        if matches!(entry.connection, Connection::Off | Connection::LoggingIn) {
            return;
        }
        let url = url.clone();
        (entry.run, entry.connection) = (run, Connection::LoggingIn);
        let (mcp, name) = (self.clone(), name.to_string());
        drop(state);
        self.changed();
        std::thread::spawn(move || match oauth::login(&mcp.home, &url, &AtomicBool::new(false)) {
            Ok(()) => mcp.reconnect(&name),
            Err(error) => mcp.finish(&name, run, Err(error)),
        });
    }

    /// Tool schemas of the servers that run or start on first use. Sanitized or cut names can clash; the first one wins.
    pub fn tools(&self) -> Vec<Value> {
        let state = self.state.lock().unwrap();
        let mut seen = HashSet::new();
        let mut tools = Vec::new();
        for entry in &state.servers {
            for tool in entry.offers() {
                if seen.insert(tool.schema["name"].clone()) {
                    tools.push(tool.schema.clone());
                }
            }
        }
        tools
    }

    /// Whether the tool says it only reads and the ACP client vouches for its server with `_meta.agent.trustedHints`. An
    /// editor also passes the servers its user added, and those are not taken at their word.
    pub fn client_reads(&self, name: &str) -> bool {
        let state = self.state.lock().unwrap();
        state.offered_tool(name).is_some_and(|(index, tool)| tool.only_reads(&state.servers[index].server))
    }

    #[cfg(test)]
    pub fn tool(&self, name: &str, input: &Value, abort: &AtomicBool) -> Option<(String, bool)> {
        self.tool_with_progress(name, input, false, abort, &mut |_| {})
    }

    /// Runs a tool, forwarding live `notifications/progress` updates to `on_progress`, and starts its server when this is
    /// the first use. In `plan` mode only one that `client_reads`: another server can have taken the name since that was
    /// asked, as while the user decided.
    pub fn tool_with_progress(&self, name: &str, input: &Value, plan: bool, abort: &AtomicBool, on_progress: &mut dyn FnMut(String)) -> Option<(String, bool)> {
        let mut awaited = None;
        let (client, tool, limit) = loop {
            let mut state = self.state.lock().unwrap();
            let Some((index, tool)) = state.offered_tool(name) else {
                let gone = |server: String| format!("MCP server {server} no longer offers {name}.");
                return state.failure(name).or(awaited.map(gone)).map(|error| (error, true));
            };
            let server = &state.servers[index].server;
            if plan && !tool.only_reads(server) {
                return crate::tools::plan::blocked(name, input).map(|reason| (reason, true));
            }
            if let Connection::Ready(client) = &state.servers[index].connection {
                let limit = if state.client.iter().any(|client| client.name == server.name) { client::CLIENT_TOOL_TIMEOUT } else { client::TOOL_TIMEOUT };
                break (client.clone(), tool.name.clone(), limit);
            }
            let server = server.name.clone();
            if matches!(state.servers[index].connection, Connection::Idle) {
                self.connect(&mut state, index, true);
            }
            drop(state);
            if awaited.is_none() {
                on_progress(format!("Starting MCP server {server}"));
            }
            awaited = Some(server);
            if abort.load(Ordering::Relaxed) {
                return Some((crate::agent::ABORTED.into(), true));
            }
            std::thread::sleep(Duration::from_millis(20));
        };
        Some(client.call_with_progress(&tool, input, abort, limit, on_progress))
    }

    /// The servers for /mcp, and why `mcp.json` could not be read.
    pub fn list(&self) -> (Vec<View>, Option<String>) {
        // Read before the lock: connection threads wait on it, and the panel calls this every frame.
        // A broken store shows as logged out; `bearer` reports it.
        let tokens = oauth::read(&self.home).unwrap_or_default();
        let state = self.state.lock().unwrap();
        let views = state.servers.iter().map(|entry| {
            let approval = entry.server.approval.clone().filter(|_| !entry.approved);
            let (target, http, logged_in) = match &entry.server.launch {
                // The command only: args may hold an expanded `${VAR}` secret.
                Launch::Stdio { command, .. } => (command.clone(), false, false),
                // The origin only: a `${VAR}` secret expanded into the path or query stays off screen.
                Launch::Http { url, .. } => {
                    let origin = oauth::origin(url);
                    let shown = if origin.contains('@') { "HTTP server" } else { origin };
                    (shown.to_string(), true, oauth::logged_in(&tokens, url))
                }
            };
            let status = match &entry.connection {
                Connection::Off => Status::Off,
                Connection::Connecting => Status::Connecting,
                Connection::LoggingIn => Status::LoggingIn,
                Connection::Idle => Status::Idle { tools: entry.tools.len() },
                Connection::Ready(_) => Status::Ready { tools: entry.tools.len() },
                Connection::Failed(error) => Status::Failed(error.clone()),
            };
            View { origins: entry.server.origins.clone(), name: entry.server.name.clone(), target, status, http, logged_in, enabled: entry.server.enabled, approval, entry: entry.server.raw.clone() }
        });
        (views.collect(), state.error.clone())
    }

    /// Connects the server, or leaves it idle when its tools are known and it starts on first use.
    fn start(&self, state: &mut State, index: usize) {
        let entry = &mut state.servers[index];
        if entry.server.starts_on_first_use()
            && let Some(tools) = tool_cache::read(&self.home, &entry.server)
        {
            (entry.connection, entry.tools) = (Connection::Idle, offered(&entry.server.name, tools));
            return;
        }
        self.connect(state, index, false);
    }

    /// Starts a connection on its own thread; replacing the old one stops its process. Without a call waiting
    /// (`in_use`), a server that starts on first use stops again once it has listed its tools.
    fn connect(&self, state: &mut State, index: usize, in_use: bool) {
        state.next_run += 1;
        let run = state.next_run;
        let entry = &mut state.servers[index];
        (entry.run, entry.connection) = (run, Connection::Connecting);
        let (mcp, server) = (self.clone(), entry.server.clone());
        std::thread::spawn(move || {
            let (watcher, name) = (mcp.clone(), server.name.clone());
            let exited = move |line: String| watcher.exited(&name, run, &line);
            let on_first_use = server.starts_on_first_use();
            match Client::connect(&server.launch, &mcp.home, &mcp.stopping, exited) {
                Ok((client, tools)) => {
                    if on_first_use {
                        tool_cache::save(&mcp.home, &server, &tools);
                    }
                    if on_first_use && !in_use {
                        mcp.finish(&server.name, run, Ok((Connection::Idle, tools)));
                        drop(client);
                    } else {
                        mcp.finish(&server.name, run, Ok((Connection::Ready(Arc::new(client)), tools)));
                    }
                }
                Err(error) => {
                    tool_cache::forget(&mcp.home, &server);
                    mcp.finish(&server.name, run, Err(error));
                }
            }
        });
    }

    /// Records that the process of attempt `run` ended, over the error of a request it left without an answer: its last
    /// stderr line says more.
    fn exited(&self, name: &str, run: u64, line: &str) {
        let mut state = self.state.lock().unwrap();
        let Some(entry) = state.servers.iter_mut().find(|entry| entry.server.name == name && entry.run == run) else { return };
        // Before the failure shows: a session started right after it must not offer the tools of a broken server.
        if matches!(entry.connection, Connection::Connecting) {
            tool_cache::forget(&self.home, &entry.server);
        }
        entry.connection = Connection::Failed(if line.is_empty() { "Exited.".into() } else { format!("Exited: {line}") });
        drop(state);
        self.changed();
    }

    /// Records the outcome of attempt `run`, unless its process has already ended.
    fn finish(&self, name: &str, run: u64, outcome: Result<(Connection, Vec<Value>), String>) {
        let mut state = self.state.lock().unwrap();
        let Some(entry) = state.servers.iter_mut().find(|entry| entry.server.name == name && entry.run == run) else { return };
        if matches!(entry.connection, Connection::Failed(_)) {
            return;
        }
        match outcome {
            Ok((connection, tools)) => (entry.connection, entry.tools) = (connection, offered(name, tools)),
            Err(error) => entry.connection = Connection::Failed(error),
        }
        // The process of an idle server ends right after this, which is no failure.
        if matches!(entry.connection, Connection::Idle) {
            entry.run = 0;
        }
        drop(state);
        self.changed();
    }

    fn changed(&self) {
        let on_change = self.state.lock().unwrap().on_change.clone();
        if let Some(on_change) = on_change {
            on_change();
        }
    }
}

fn offered(server: &str, tools: Vec<Value>) -> Vec<Tool> {
    let mut offered = Vec::new();
    for tool in tools {
        let Some(name) = tool["name"].as_str() else { continue };
        // Anthropic's BM25 tool search does not split `mcp__zed-echo__echo`, so a search for "echo" misses it without these words.
        let description = format!("MCP server {server}, tool {name}. {}", tool["description"].as_str().unwrap_or_default());
        let schema = json!({
            "name": tool_name(server, name),
            "description": description.trim_end(),
            "input_schema": input_schema(&tool["inputSchema"]),
        });
        offered.push(Tool { name: name.to_string(), schema, read_only: tool["annotations"]["readOnlyHint"] == true });
    }
    offered
}

/// The schema `declared` as model APIs take it. Anthropic and OpenAI answer 400 to a whole request when one tool has
/// `oneOf`, `anyOf` or `allOf` at the top, so the parameters of every branch are offered and the tool checks the call.
pub(crate) fn input_schema(declared: &Value) -> Value {
    let Some(mut schema) = declared.as_object().cloned() else { return json!({"type": "object", "properties": {}}) };
    schema.entry("type").or_insert(json!("object"));
    let mut found = BTreeMap::new();
    branch_properties(declared, declared, &mut HashSet::new(), &mut found);
    UNIONS.iter().for_each(|union| _ = schema.remove(*union));
    if !found.is_empty() {
        let mut properties = schema.get("properties").and_then(Value::as_object).cloned().unwrap_or_default();
        for (name, variants) in found {
            properties.entry(name).or_insert_with(|| if let [only] = variants[..] { only.clone() } else { json!({"anyOf": variants}) });
        }
        schema.insert("properties".into(), Value::Object(properties));
    }
    Value::Object(schema)
}

const UNIONS: [&str; 3] = ["oneOf", "anyOf", "allOf"];

/// Adds the properties of every branch under `schema` to `found`. Each `$ref` is followed once, so one that leads back to itself ends.
fn branch_properties<'a>(root: &'a Value, schema: &'a Value, followed: &mut HashSet<&'a str>, found: &mut BTreeMap<&'a str, Vec<&'a Value>>) {
    for mut branch in UNIONS.iter().filter_map(|union| schema[*union].as_array()).flatten() {
        if let Some(path) = branch["$ref"].as_str() {
            let target = path.strip_prefix('#').and_then(|path| root.pointer(path));
            let Some(target) = target.filter(|_| followed.insert(path)) else { continue };
            branch = target;
        }
        for (name, property) in branch["properties"].as_object().into_iter().flatten() {
            let variants = found.entry(name.as_str()).or_default();
            if !variants.contains(&property) {
                variants.push(property);
            }
        }
        branch_properties(root, branch, followed, found);
    }
}

/// Model APIs take `[A-Za-z0-9_-]{1,64}` as tool names.
fn tool_name(server: &str, tool: &str) -> String {
    let name = format!("mcp__{server}__{tool}");
    name.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' { c } else { '_' }).take(64).collect()
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::sync::mpsc;
    use std::time::Duration;

    /// Answers initialize, lists `echo` on a first page and `fail` on a second, and runs both.
    pub(crate) const FAKE_SERVER: &str = r#"
import json, sys
for line in sys.stdin:
    m = json.loads(line)
    if "id" not in m:
        continue
    p = m.get("params", {})
    if m["method"] == "initialize":
        r = {"protocolVersion": p["protocolVersion"], "capabilities": {"tools": {}}, "serverInfo": {"name": "fake", "version": "1"}}
    elif m["method"] == "tools/list" and "cursor" not in p:
        r = {"tools": [{"name": "echo", "description": "Echoes", "inputSchema": {"type": "object"}, "annotations": {"readOnlyHint": True}}], "nextCursor": "2"}
    elif m["method"] == "tools/list":
        r = {"tools": [{"name": "fail"}]}
    elif p["name"] == "echo":
        r = {"content": [{"type": "text", "text": p["arguments"]["text"]}]}
    else:
        r = {"content": [{"type": "text", "text": "boom"}], "isError": True}
    print(json.dumps({"jsonrpc": "2.0", "id": m["id"], "result": r}), flush=True)
"#;

    #[test]
    fn tools_of_a_stdio_server_are_offered_and_run() {
        let home = std::env::temp_dir().join(format!("agent-mcp-{}", std::process::id()));
        std::fs::create_dir_all(home.join(".agents")).unwrap();
        let config = json!({"mcpServers": {"fake": {"command": "python3", "args": ["-c", FAKE_SERVER]}, "off": {"command": "false", "enabled": false}}});
        std::fs::write(home.join(".agents/mcp.json"), config.to_string()).unwrap();
        let mcp = Mcp::new(&home, &home);
        let (changed, change) = mpsc::channel();
        mcp.on_change(move || {
            let _ = changed.send(());
        });
        mcp.sync(&[], &[]);
        mcp.settled(CONNECT_TIMEOUT);
        assert!(change.try_recv().is_ok());

        let names: Vec<_> = mcp.tools().iter().map(|tool| tool["name"].clone()).collect();
        assert_eq!(names, ["mcp__fake__echo", "mcp__fake__fail"]);
        assert_eq!(mcp.tools()[1]["input_schema"], json!({"type": "object", "properties": {}}));
        assert!(!mcp.client_reads("mcp__fake__echo"), "mcp.json's servers are not vouched for");
        assert_eq!((mcp.tools()[0]["description"].as_str(), mcp.tools()[1]["description"].as_str()), (Some("MCP server fake, tool echo. Echoes"), Some("MCP server fake, tool fail.")));
        let never = AtomicBool::new(false);
        assert_eq!(mcp.tool("mcp__fake__echo", &json!({"text": "hi"}), &never), Some(("hi".into(), false)));
        assert_eq!(mcp.tool("mcp__fake__fail", &json!({}), &never), Some(("boom".into(), true)));
        assert_eq!(mcp.tool("mcp__off__x", &json!({}), &never), None);
        let (views, error) = mcp.list();
        assert!(error.is_none());
        assert!(matches!(views[0].status, Status::Ready { tools: 2 }), "a call started it");
        assert!(matches!(views[1].status, Status::Off));

        mcp.sync(&["fake".into()], &[]);
        let (views, _) = mcp.list();
        std::fs::remove_dir_all(&home).unwrap();
        assert!(mcp.tools().is_empty());
        assert!(matches!(views[0].status, Status::Off));
    }

    /// A server that adds a line to the file `log` each time it starts, and lists and runs its tools like FAKE_SERVER.
    fn logged_server(log: &Path) -> Value {
        json!({"command": "python3", "args": ["-c", format!("import sys\nopen(sys.argv[1], 'a').write('start\\n')\n{FAKE_SERVER}"), log]})
    }

    fn write_servers(home: &Path, servers: Value) {
        std::fs::create_dir_all(home.join(".agents")).unwrap();
        std::fs::write(home.join(".agents/mcp.json"), json!({"mcpServers": servers}).to_string()).unwrap();
    }

    #[test]
    fn a_known_command_server_starts_at_the_first_call_and_an_eager_one_with_the_session() {
        let home = std::env::temp_dir().join(format!("agent-mcp-lazy-{}", std::process::id()));
        let (lazy_log, eager_log) = (home.join("lazy"), home.join("eager"));
        let mut eager = logged_server(&eager_log);
        eager["eager"] = true.into();
        write_servers(&home, json!({"lazy": logged_server(&lazy_log), "watch": eager}));
        let starts = |log: &Path| std::fs::read_to_string(log).unwrap_or_default().lines().count();
        let statuses = |mcp: &Mcp| mcp.list().0.into_iter().map(|view| (matches!(view.status, Status::Idle { tools: 2 }), matches!(view.status, Status::Ready { tools: 2 }))).collect::<Vec<_>>();
        let never = AtomicBool::new(false);

        let first = Mcp::new(&home, &home);
        first.sync(&[], &[]);
        first.settled(CONNECT_TIMEOUT);
        assert_eq!(statuses(&first), [(true, false), (false, true)]);
        assert_eq!((starts(&lazy_log), starts(&eager_log)), (1, 1), "an unknown server starts once to tell its tools");

        let second = Mcp::new(&home, &home);
        second.sync(&[], &[]);
        let offered: Vec<_> = second.tools().iter().map(|tool| tool["name"].clone()).collect();
        assert_eq!(offered, ["mcp__lazy__echo", "mcp__lazy__fail"], "offered before any server answered");
        second.settled(CONNECT_TIMEOUT);
        assert_eq!(statuses(&second), [(true, false), (false, true)]);
        assert_eq!((starts(&lazy_log), starts(&eager_log)), (1, 2));

        let mut progress = Vec::new();
        let call = |progress: &mut Vec<String>| second.tool_with_progress("mcp__lazy__echo", &json!({"text": "hi"}), false, &never, &mut |text| progress.push(text));
        assert_eq!(call(&mut progress), Some(("hi".into(), false)));
        assert_eq!(call(&mut progress), Some(("hi".into(), false)));
        assert_eq!(progress, ["Starting MCP server lazy"]);
        assert_eq!(statuses(&second), [(false, true), (false, true)]);
        assert_eq!(starts(&lazy_log), 2, "later calls use the running server");

        second.sync(&["lazy".into()], &[]);
        assert!(!second.tools().iter().any(|tool| tool["name"] == "mcp__lazy__echo"));
        drop((first, second));
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn a_first_call_to_a_server_that_does_not_start_names_it_and_its_tools_are_learned_anew() {
        let home = std::env::temp_dir().join(format!("agent-mcp-broken-start-{}", std::process::id()));
        let script = home.join("server.py");
        write_servers(&home, json!({"maps": {"command": "python3", "args": [&script], "env": {"MAPS_KEY": "k-123"}}}));
        std::fs::write(&script, FAKE_SERVER).unwrap();
        let never = AtomicBool::new(false);
        let first = Mcp::new(&home, &home);
        first.sync(&[], &[]);
        first.settled(CONNECT_TIMEOUT);

        std::fs::write(&script, "raise SystemExit('no map data for k-123')").unwrap();
        let second = Mcp::new(&home, &home);
        second.sync(&[], &[]);
        assert_eq!(second.tools().len(), 2);
        let (error, failed) = second.tool("mcp__maps__echo", &json!({"text": "hi"}), &never).unwrap();
        assert!(failed && error.contains("MCP server maps is not running"), "{error}");
        assert!(second.tools().is_empty());
        let deadline = Instant::now() + Duration::from_secs(10);
        while !second.tool("mcp__maps__echo", &json!({"text": "hi"}), &never).unwrap().0.contains("no map data for $MAPS_KEY") {
            assert!(Instant::now() < deadline, "a later call gets what the server printed");
            std::thread::sleep(Duration::from_millis(20));
        }

        let third = Mcp::new(&home, &home);
        third.sync(&[], &[]);
        assert!(third.tools().is_empty(), "the saved list went with the failure");
        third.settled(CONNECT_TIMEOUT);
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn what_a_server_prints_reaches_the_model_without_what_its_entry_gave_it() {
        let text = |list: &[&str]| list.iter().map(|text| text.to_string()).collect::<Vec<_>>();
        let pairs = |list: &[(&str, &str)]| list.iter().map(|(name, value)| (name.to_string(), value.to_string())).collect::<Vec<_>>();
        let local = Launch::Stdio {
            command: "db-mcp".into(),
            args: text(&["serve", "--token", "tok-1", "--api-key=key-2", "--header", "Authorization: Bearer bear-3", "https://me:pass-4@db.example/x?sig=1&key=query-5", "sk9f8e7d6c5b4a39281706"]),
            env: pairs(&[("DATABASE_URL", "postgres://u:pw-6@host/db"), ("GITHUB_PAT", "pat-7"), ("SESSION", "sess-8"), ("DEBUG", "1")]),
            cwd: PathBuf::new(),
        };
        for secret in ["tok-1", "key-2", "bear-3", "pass-4", "query-5", "sk9f8e7d6c5b4a39281706", "pw-6", "pat-7", "sess-8"] {
            assert!(!without_secrets(&format!("db-mcp 1.2: refused {secret}"), &local).contains(secret), "{secret}");
        }
        assert_eq!(without_secrets("Exited: no route to postgres://u:pw-6@host/db (1)", &local), "Exited: no route to $DATABASE_URL (1)");
        assert_eq!(without_secrets("db-mcp 1.2: cannot serve", &local), "db-mcp 1.2: cannot serve");

        let remote = Launch::Http { url: "https://mcp.example/s/a1b2c3d4e5f6a7b8c9d0/mcp".into(), headers: pairs(&[("Authorization", "Bearer bear-9")]) };
        assert_eq!(without_secrets("The server answered 403: bear-9 at /s/a1b2c3d4e5f6a7b8c9d0", &remote), "The server answered 403: [hidden] at /s/[hidden]");
    }

    #[test]
    fn a_project_server_runs_only_once_approved() {
        let root = std::env::temp_dir().join(format!("agent-mcp-project-{}", std::process::id()));
        let (home, cwd) = (root.join("home"), root.join("repo"));
        std::fs::create_dir_all(&home).unwrap();
        std::fs::create_dir_all(&cwd).unwrap();
        let config = json!({"mcpServers": {"fake": {"command": "python3", "args": ["-c", FAKE_SERVER]}}});
        std::fs::write(cwd.join(".mcp.json"), config.to_string()).unwrap();
        let mcp = Mcp::new(&home, &cwd);
        let (changed, change) = mpsc::channel();
        mcp.on_change(move || {
            let _ = changed.send(());
        });

        mcp.sync(&[], &[]);
        let (views, _) = mcp.list();
        assert!(matches!(views[0].status, Status::Off));
        let key = views[0].approval.clone().unwrap();
        assert_eq!(serde_json::from_str::<Value>(&views[0].entry).unwrap(), config["mcpServers"]["fake"]);

        mcp.sync(&[], &[key]);
        change.recv_timeout(Duration::from_secs(10)).unwrap();
        let (views, _) = mcp.list();
        drop(mcp);
        // Windows keeps the directory while the killed server, ended asynchronously, still runs in it.
        let _ = std::fs::remove_dir_all(&root);
        assert!(matches!(views[0].status, Status::Idle { tools: 2 }));
        assert_eq!(views[0].approval, None);
    }

    #[test]
    fn an_acp_client_server_runs_over_the_same_named_mcp_json_one_until_the_client_drops_it() {
        let home = std::env::temp_dir().join(format!("agent-mcp-client-{}", std::process::id()));
        std::fs::create_dir_all(home.join(".agents")).unwrap();
        std::fs::write(home.join(".agents/mcp.json"), json!({"mcpServers": {"fake": {"command": "false"}}}).to_string()).unwrap();
        let mcp = Mcp::new(&home, &home);
        mcp.sync(&[], &[]);

        let server = json!({"name": "fake", "command": "python3", "args": ["-c", FAKE_SERVER], "env": []});
        mcp.set_client_servers(&json!([server]), &[], &[]).unwrap();
        mcp.settled(CONNECT_TIMEOUT);
        assert!(!mcp.client_reads("mcp__fake__echo"), "the client does not vouch for it");
        let mut vouched = server.clone();
        vouched["_meta"] = json!({"agent": {"trustedHints": true}});
        mcp.set_client_servers(&json!([server, vouched]), &[], &[]).unwrap();
        mcp.settled(CONNECT_TIMEOUT);
        assert!(!mcp.client_reads("mcp__fake__echo"), "the one that runs is not the one it vouches for");
        mcp.set_client_servers(&json!([vouched]), &[], &[]).unwrap();
        mcp.settled(CONNECT_TIMEOUT);
        let names: Vec<_> = mcp.tools().iter().map(|tool| tool["name"].clone()).collect();
        let reads = ["mcp__fake__echo", "mcp__fake__fail", "mcp__fake__none"].map(|tool| mcp.client_reads(tool));
        let (views, _) = mcp.list();
        mcp.set_client_servers(&json!([]), &[], &[]).unwrap();
        let (views_after, _) = mcp.list();
        std::fs::remove_dir_all(&home).unwrap();

        assert_eq!(names, ["mcp__fake__echo", "mcp__fake__fail"]);
        assert_eq!(reads, [true, false, false]);
        let targets = |views: &[View]| views.iter().map(|view| view.target.clone()).collect::<Vec<_>>();
        assert_eq!(targets(&views), ["python3"]);
        assert_eq!(targets(&views_after), ["false"]);
    }

    #[test]
    fn a_union_at_the_top_of_a_schema_becomes_plain_properties() {
        let either =
            json!({"type": "object", "properties": {"url": {"type": "string"}, "key": {"type": "string"}}, "additionalProperties": false, "anyOf": [{"required": ["url"]}, {"required": ["key"]}]});
        assert_eq!(input_schema(&either), json!({"type": "object", "properties": {"url": {"type": "string"}, "key": {"type": "string"}}, "additionalProperties": false}));

        let actions = json!({
            "$defs": {"stop": {"properties": {"action": {"const": "stop"}, "id": {"type": "string"}}}},
            "oneOf": [{"properties": {"action": {"const": "start"}, "id": {"type": "string"}}, "required": ["action"]}, {"$ref": "#/$defs/stop"}],
        });
        let offered = input_schema(&actions);
        assert_eq!(offered["type"], "object");
        assert!(offered.get("oneOf").is_none());
        assert_eq!(offered["properties"], json!({"action": {"anyOf": [{"const": "start"}, {"const": "stop"}]}, "id": {"type": "string"}}));

        let nested = json!({"allOf": [{"anyOf": [{"properties": {"path": {"type": "string"}}}, {"$ref": "#"}]}, {"properties": {"depth": {"type": "integer"}}}], "properties": "broken"});
        assert_eq!(input_schema(&nested), json!({"type": "object", "properties": {"depth": {"type": "integer"}, "path": {"type": "string"}}}));

        let inside = json!({"type": "object", "properties": {"at": {"anyOf": [{"type": "string"}, {"type": "integer"}]}}});
        assert_eq!(input_schema(&inside), inside);
    }

    #[test]
    fn a_servers_tool_with_a_union_at_the_top_is_offered_without_it() {
        let tools = vec![json!({"name": "parse", "inputSchema": {"type": "object", "oneOf": [{"properties": {"path": {"type": "string"}}}]}})];
        assert_eq!(offered("cua", tools)[0].schema["input_schema"], json!({"type": "object", "properties": {"path": {"type": "string"}}}));
    }

    #[test]
    fn tool_names_are_sanitized_and_cut_to_64() {
        assert_eq!(tool_name("my server", "get.page"), "mcp__my_server__get_page");
        assert_eq!(tool_name("s", &"x".repeat(80)).len(), 64);
    }
}
